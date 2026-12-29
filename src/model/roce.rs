//! RoCEv2, reliable connections: a flow is a queue pair, sent at a rate that congestion
//! control sets. after a loss go-back-N, or selective retransmission as in IRN. a host with
//! several ports sends each flow on one of those that lead to the receiver, by its id.
//! simplified: an ACK says that a packet arrived marked, where a NIC sends a CNP of its own

pub mod bolt;
pub mod control;
pub mod dcqcn;
pub mod dctcp;
pub mod hpcc;
pub mod powertcp;
pub mod swift;
pub mod timely;

use super::directory::HostId;
use super::host::{Flow, Nic, Transport};
use super::packet::{Address, Ecn, Packet};
use super::port::CLASSES;
use super::program::Hop;
use super::program::telemetry::TelemetryHeader;
use super::psn::PsnSet;
use crate::kernel::{Duration, Time};
use control::{Feedback, Progress, RateControl};
use std::collections::BTreeMap;
use std::hash::Hash;

#[derive(Clone, Copy, Debug)]
pub struct Config {
    /// payload of a full packet
    pub mss: u32,
    /// what a data packet has besides, telemetry included
    pub header: u32,
    /// bytes of an ACK or a NACK
    pub ack_size: u32,
    /// of data, the first of `classes`. a flow takes the one that the fewest have, so that a
    /// switch can pause it alone, as BFC does
    pub class: u8,
    pub classes: u8,
    pub ack_class: u8,
    /// a receiver acknowledges once this many payload bytes have come since the last ACK,
    /// and at the end of a flow. 1 for every packet. keep it within the window: a sender
    /// whose window is closed waits for an ACK, and none comes before the RTO
    pub ack_every: u64,
    /// minimum time between two NACKs for the same byte, with go-back-N
    pub nack_interval: Duration,
    /// a NACK says that a packet came marked: NICs slow down for one that comes out of order
    pub cnp_with_nack: bool,
    /// nothing newly acknowledged for this long: back to the first byte that is not.
    /// without it a flow that loses its last packet never ends
    pub rto: Option<Duration>,
    /// instead of go-back-N
    pub irn: Option<Irn>,
    /// an ACK that changes the rate moves the packet that waits. without it the gap after a
    /// packet is what the rate was as it left
    pub reschedule: bool,
}

/// IRN (Mittal et al., SIGCOMM 2018): the receiver keeps what comes after a gap and names it in
/// a NACK, for each such packet. the sender sends again only what is lost: the first packet not
/// acknowledged, and others once a later one is
#[derive(Clone, Copy, Debug)]
pub struct Irn {
    /// BDP-FC: a new packet leaves with fewer than this many in flight, counted from the first
    /// not acknowledged to the last sent
    pub cap: u32,
    /// with this many in flight, or fewer, the RTO is `rto_low`, and `Config::rto` with more
    pub few: u32,
    pub rto_low: Duration,
}

/// `C`: congestion control. each flow has a clone
#[derive(Clone)]
pub struct Roce<C: RateControl> {
    config: Config,
    control: C,
    sending: BTreeMap<u32, Box<Sending<C>>>,
    ports: Vec<Serving>,
    receiving: BTreeMap<(HostId, u32), Receiving>,
    /// flows that have arrived, by their size: a packet that comes again is acknowledged
    arrived: BTreeMap<(HostId, u32), u64>,
}

#[derive(Clone)]
struct Sending<C> {
    flow: Flow,
    began: Time,
    /// first byte not acknowledged in order, and the next to send. with IRN, that is new
    unacknowledged: u64,
    next: u64,
    /// IRN: packets acknowledged, in order or not, and the recovery that goes on
    acknowledged: PsnSet,
    recovery: Option<Recovery>,
    /// the first byte of the packet that goes next, if one may: `Roce::schedule` sees to it
    ready: Option<u64>,
    /// packets sent, and timeouts
    sent: u32,
    timeouts: u32,
    control: C,
    /// the last packet: when it left, its bytes, and the gap its rate asked for
    last: (Time, u32, Duration),
    /// when an ACK last said something new, and when the timer goes off
    progress: Time,
    wake: Time,
    /// where the flow goes, from which port, and in which class
    dst: Address,
    port: u32,
    class: u8,
}

#[derive(Clone, Copy)]
struct Recovery {
    /// where it began: this packet is sent again whether or not a later one has arrived
    first: u32,
    /// it ends when all packets are acknowledged that were sent before it
    until: u32,
    /// packets before this one it has been through
    next: u32,
}

/// how the flows of one port take turns
#[derive(Clone, Default)]
struct Serving {
    /// a packet of ours is at the port
    busy: bool,
    /// the flow served last
    turn: u32,
    /// the minimum time a pending `Timer::Pace` is for
    wake: Option<Time>,
    /// by id, when each flow may send. `Time::MAX`: not before an ACK or a timeout
    flows: Vec<(u32, Time)>,
}

impl Serving {
    /// the place of a flow, or where it belongs
    fn find(&self, id: u32) -> Result<usize, usize> {
        self.flows.binary_search_by_key(&id, |flow| flow.0)
    }

    /// the flow whose turn it is, of those that may send and are not paused, or the time when
    /// the first of them may
    #[inline(always)]
    fn next(&self, now: Time, paused: impl Fn(u32) -> bool) -> Result<u32, Time> {
        // the flows after the one served last, then the others and that one
        let next = self.flows.partition_point(|flow| flow.0 <= self.turn);
        let (last, first) = self.flows.split_at(next);
        let mut turns = first.iter().chain(last);
        if let Some((id, _)) = turns.find(|flow| flow.1 <= now && !paused(flow.0)) {
            return Ok(*id);
        }
        let waiting = self.flows.iter().filter(|flow| !paused(flow.0));
        Err(waiting.map(|flow| flow.1).min().unwrap_or(Time::MAX))
    }
}

#[derive(Clone, Default)]
struct Receiving {
    /// next byte in order
    expected: u64,
    /// IRN: the packets that have come
    arrived: PsnSet,
    /// payload bytes since the last ACK, and whether one of their packets was marked
    unacknowledged: u64,
    marked: bool,
    /// the last NACK: for which byte, and when
    nack: Option<(u64, Time)>,
}

/// `T`: what switches add on the way
#[derive(Clone, PartialEq, Eq, Hash, Debug)]
pub struct Header<T> {
    src: HostId,
    /// `Flow::id` at its sender
    flow: u32,
    kind: Kind,
    /// when the data packet left, which its ACK brings back
    left: Time,
    pub telemetry: T,
}

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
enum Kind {
    /// first byte, payload, and the size of the flow
    Data { at: u64, payload: u32, size: u64 },
    /// next byte in order at the receiver, and whether a packet was marked
    Ack { expected: u64, marked: bool },
    /// the same, after a gap, for the packet of byte `arrived`
    Nack {
        expected: u64,
        marked: bool,
        arrived: u64,
    },
    /// a congestion notification, from a switch to the sender
    Notification,
}

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
#[non_exhaustive]
pub enum Timer {
    /// a flow of this port may send now
    Pace(u32),
    Rto(u32),
}

/// written by a sender
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
#[non_exhaustive]
pub enum Record {
    /// the last byte of a flow is acknowledged
    #[non_exhaustive]
    Done {
        flow: u32,
        dst: HostId,
        size: u64,
        /// flow completion time: from `Transport::start` to the last ACK at the sender
        fct: Duration,
        /// packets sent again
        retransmits: u32,
        /// RTO expirations
        timeouts: u32,
    },
    /// a NACK or a timeout sent the flow back to byte `to`. with IRN, recovery began there
    #[non_exhaustive]
    GoBackN { flow: u32, to: u64 },
}

impl<C: RateControl> Roce<C> {
    pub fn new(config: Config, control: C) -> Roce<C> {
        assert!(config.mss > 0 && config.ack_every > 0);
        let classes = usize::from(config.class) + usize::from(config.classes);
        assert!(config.classes > 0 && classes <= CLASSES);
        Roce {
            config,
            control,
            sending: BTreeMap::new(),
            ports: Vec::new(),
            receiving: BTreeMap::new(),
            arrived: BTreeMap::new(),
        }
    }

    /// congestion control of a flow not yet done with
    pub fn control(&self, flow: u32) -> Option<&C> {
        self.sending.get(&flow).map(|sending| &sending.control)
    }

    /// bytes of a flow it sends that are acknowledged
    pub fn snd_una(&self, flow: u32) -> Option<u64> {
        self.sending
            .get(&flow)
            .map(|sending| sending.unacknowledged)
    }

    /// for a new flow at `port`
    fn class(&self, port: u32) -> u8 {
        let Config { class, classes, .. } = self.config;
        if classes == 1 {
            return class;
        }
        let mut flows = [0; CLASSES];
        for sending in self.sending.values().filter(|flow| flow.port == port) {
            flows[usize::from(sending.class)] += 1;
        }
        let fewest = (class..class + classes).min_by_key(|class| flows[usize::from(*class)]);
        fewest.expect("one class at least")
    }

    /// notes when a flow of `port` may send, after an event that may have changed it
    fn schedule(&mut self, id: u32, port: u32, now: Time) {
        let sending = self.sending.get_mut(&id).expect("a flow not done with");
        sending.ready = sending.next_packet(&self.config);
        let at = match sending.ready {
            Some(_) => sending.paced(now, self.config.reschedule),
            None => Time::MAX,
        };
        let serving = &mut self.ports[port as usize];
        match serving.find(id) {
            Ok(place) => serving.flows[place].1 = at,
            Err(place) => serving.flows.insert(place, (id, at)),
        }
    }

    /// gives `port` the next packet of a flow that may send, or waits for the first that may
    fn serve<N: Nic<Roce<C>>>(&mut self, port: u32, nic: &mut N) {
        let now = nic.now();
        let serving = &mut self.ports[port as usize];
        if serving.busy {
            return;
        }
        let next = if self.config.classes == 1 {
            serving.next(now, |_| false)
        } else if nic.is_idle(port) {
            serving.next(now, |id| nic.is_paused(port, self.sending[&id].class))
        } else {
            // a packet that waited behind an ACK could be paused there, and hold up the others
            serving.busy = true;
            return nic.notify_idle(port);
        };
        match next {
            Ok(id) => {
                (serving.turn, serving.busy) = (id, true);
                self.send(id, port, nic);
                self.schedule(id, port, now);
                nic.notify_idle(port);
            }
            Err(at) => {
                if at < Time::MAX && serving.wake.is_none_or(|wake| wake > at || wake <= now) {
                    serving.wake = Some(at);
                    nic.timer(at - now, Timer::Pace(port));
                }
            }
        }
    }

    fn send<N: Nic<Roce<C>>>(&mut self, id: u32, port: u32, nic: &mut N) {
        let Config { mss, header, .. } = self.config;
        let sending = self.sending.get_mut(&id).expect("picked");
        let at = sending.ready.expect("it may send");
        let flow = sending.flow;
        let payload = (flow.size - at).min(mss.into()) as u32;
        let data = Header {
            src: nic.host(),
            flow: id,
            kind: Kind::Data {
                at,
                payload,
                size: flow.size,
            },
            left: nic.now(),
            telemetry: sending.control.stamp(Progress {
                at,
                size: flow.size,
            }),
        };
        let packet = Packet {
            entropy: id,
            class: sending.class,
            ecn: Ecn::Ect,
            ..Packet::new(sending.dst, nic.address(port), header + payload, data)
        };
        sending.sent += 1;
        if at == sending.next {
            sending.next += u64::from(payload);
        } else if let Some(recovery) = &mut sending.recovery {
            recovery.next += 1;
        }
        let gap = sending.control.rate(nic.now()).time(packet.bytes.into());
        sending.last = (nic.now(), packet.bytes, gap);
        nic.send(port, packet);
    }

    fn data<N: Nic<Roce<C>>>(
        &mut self,
        port: u32,
        packet: Packet<Header<C::Telemetry>>,
        (at, payload, size): (u64, u32, u64),
        nic: &mut N,
    ) {
        let (from, id) = (packet.header.src, packet.header.flow);
        let marked = packet.ecn == Ecn::Ce;
        let reply = |kind, telemetry| {
            let header = Header {
                src: nic.host(),
                flow: id,
                kind,
                left: packet.header.left,
                telemetry,
            };
            Packet {
                entropy: id,
                class: self.config.ack_class,
                ..Packet::new(packet.src, packet.dst, self.config.ack_size, header)
            }
        };
        if let Some(size) = self.arrived.get(&(from, id)) {
            let kind = Kind::Ack {
                expected: *size,
                marked,
            };
            let ack = reply(kind, packet.header.telemetry.clone());
            nic.reply(port, ack);
            return;
        }
        let state = self.receiving.entry((from, id)).or_default();
        state.marked |= marked;
        let now = nic.now();
        let selective = self.config.irn.is_some();
        if selective {
            state.arrived.insert(psn(at, &self.config));
        }
        if at > state.expected {
            let again = state.nack.is_some_and(|(byte, sent)| {
                !selective && byte == state.expected && now < sent + self.config.nack_interval
            });
            if !again {
                state.nack = Some((state.expected, now));
                let kind = Kind::Nack {
                    expected: state.expected,
                    marked: std::mem::take(&mut state.marked) || self.config.cnp_with_nack,
                    arrived: at,
                };
                let nack = reply(kind, packet.header.telemetry.clone());
                nic.reply(port, nack);
            }
            return;
        }
        // one that comes again is acknowledged at once: the ACK it had may be lost
        let again = at < state.expected;
        if !again {
            state.expected += u64::from(payload);
            state.unacknowledged += u64::from(payload);
            if selective {
                let next = u64::from(state.arrived.next()) * u64::from(self.config.mss);
                state.expected = next.min(size);
            }
        }
        let ended = state.expected == size;
        if again || ended || state.unacknowledged >= self.config.ack_every {
            state.unacknowledged = 0;
            let kind = Kind::Ack {
                expected: state.expected,
                marked: std::mem::take(&mut state.marked),
            };
            let ack = reply(kind, packet.header.telemetry.clone());
            nic.reply(port, ack);
        }
        if ended {
            self.receiving.remove(&(from, id));
            self.arrived.insert((from, id), size);
            nic.received(from, id);
        }
    }

    fn acknowledged<N: Nic<Roce<C>>>(
        &mut self,
        header: Header<C::Telemetry>,
        (expected, marked, arrived): (u64, bool, Option<u64>),
        nic: &mut N,
    ) {
        let (now, id) = (nic.now(), header.flow);
        let Some(sending) = self.sending.get_mut(&id) else {
            return;
        };
        let port = sending.port;
        if expected > sending.unacknowledged {
            sending.unacknowledged = expected;
            sending.next = sending.next.max(expected);
            sending.progress = now;
        }
        if self.config.irn.is_some() && sending.selectively(arrived, &self.config) {
            sending.progress = now;
        }
        if sending.unacknowledged == sending.flow.size {
            let Sending { flow, began, .. } = **sending;
            let Sending { sent, timeouts, .. } = **sending;
            self.sending.remove(&id);
            let serving = &mut self.ports[port as usize];
            if let Ok(place) = serving.find(id) {
                serving.flows.remove(place);
            }
            nic.record(|| Record::Done {
                flow: flow.id,
                dst: flow.dst,
                size: flow.size,
                retransmits: sent - flow.packets(self.config.mss),
                timeouts,
                fct: now - began,
            });
            return nic.sent(flow);
        }
        if arrived.is_some() && sending.recovery.is_none() {
            sending.recover(&self.config, nic);
        }
        sending.control.on_ack(&Feedback {
            now,
            acknowledged: sending.unacknowledged,
            next: sending.next,
            marked,
            rtt: now - header.left,
            telemetry: &header.telemetry,
        });
        // fewer packets are in flight, which may have brought the timeout closer
        if let Some(rto) = sending.rto(&self.config)
            && sending.due(rto) < sending.wake
        {
            sending.wake = sending.due(rto).max(now + Duration::from_ps(1));
            nic.timer(sending.wake - now, Timer::Rto(id));
        }
        self.schedule(id, port, now);
        self.serve(port, nic);
    }
}

/// the number of the packet that starts at byte `at`
fn psn(at: u64, config: &Config) -> u32 {
    (at / u64::from(config.mss)) as u32
}

impl<C: RateControl> Sending<C> {
    /// the first byte of the packet it may send: one that is lost, or a new one if its window
    /// is open
    fn next_packet(&mut self, config: &Config) -> Option<u64> {
        if let Some(recovery) = &mut self.recovery {
            while self.acknowledged.has(recovery.next) {
                recovery.next += 1;
            }
            let next = recovery.next;
            if next < self.acknowledged.end() || next == recovery.first {
                return Some(u64::from(next) * u64::from(config.mss));
            }
        }
        let flight = self.next - self.unacknowledged;
        let open = self.control.window().is_none_or(|window| flight < window)
            && (config.irn).is_none_or(|irn| self.in_flight(config) < irn.cap);
        (self.next < self.flow.size && open).then_some(self.next)
    }

    /// IRN: takes in an ACK, or a NACK for the packet of byte `arrived`. whether that is news
    fn selectively(&mut self, arrived: Option<u64>, config: &Config) -> bool {
        while u64::from(self.acknowledged.next()) * u64::from(config.mss) < self.unacknowledged {
            self.acknowledged.insert(self.acknowledged.next());
        }
        let ended = |recovery: &Recovery| self.acknowledged.next() >= recovery.until;
        if self.recovery.as_ref().is_some_and(ended) {
            self.recovery = None;
        }
        arrived.is_some_and(|arrived| self.acknowledged.insert(psn(arrived, config)))
    }

    fn rto(&self, config: &Config) -> Option<Duration> {
        let few = (config.irn).filter(|irn| self.in_flight(config) <= irn.few);
        few.map(|irn| irn.rto_low).or(config.rto)
    }

    /// when the timer goes off, if nothing is sent or acknowledged until then
    fn due(&self, rto: Duration) -> Time {
        self.progress.max(self.last.0) + rto
    }

    /// in packets
    fn in_flight(&self, config: &Config) -> u32 {
        (self.next - self.unacknowledged).div_ceil(config.mss.into()) as u32
    }

    /// when its rate lets it send the next packet
    fn paced(&mut self, now: Time, reschedule: bool) -> Time {
        let (left, bytes, gap) = self.last;
        match reschedule {
            true => left + self.control.rate(now).time(bytes.into()),
            false => left + gap,
        }
    }

    /// after a NACK or a timeout
    fn recover<N: Nic<Roce<C>>>(&mut self, config: &Config, nic: &mut N) {
        let (flow, to) = (self.flow.id, self.unacknowledged);
        match config.irn {
            None => self.next = to,
            Some(_) => {
                let first = psn(to, config);
                self.recovery = Some(Recovery {
                    first,
                    until: first + self.in_flight(config),
                    next: first,
                });
            }
        }
        self.control.on_loss(nic.now());
        nic.record(|| Record::GoBackN { flow, to });
    }
}

impl<C: RateControl> Transport for Roce<C> {
    type Header = Header<C::Telemetry>;
    type Timer = Timer;
    type Record = Record;

    fn start<N: Nic<Roce<C>>>(&mut self, flow: Flow, nic: &mut N) {
        // `psn` and `sent` count them
        let _ = flow.packets(self.config.mss);
        self.ports.resize(nic.ports() as usize, Serving::default());
        let (dst, directory) = (flow.dst, nic.directory());
        let ports = || directory.ports(nic.host(), dst);
        assert!(ports().count() > 0, "no host {} to send to", dst.0);
        let port = ports()
            .nth(flow.id as usize % ports().count())
            .expect("one of them");
        let dst = directory.address(dst, port).expect("both have it");
        let began = nic.now();
        let mut sending = Sending {
            flow,
            began,
            unacknowledged: 0,
            next: 0,
            acknowledged: PsnSet::default(),
            recovery: None,
            ready: None,
            sent: 0,
            timeouts: 0,
            control: self.control.clone(),
            last: (began, 0, Duration::ZERO),
            progress: began,
            wake: Time::MAX,
            dst,
            port,
            class: self.class(port),
        };
        if let Some(rto) = sending.rto(&self.config) {
            sending.wake = began + rto;
            nic.timer(rto, Timer::Rto(flow.id));
        }
        self.sending.insert(flow.id, Box::new(sending));
        self.schedule(flow.id, port, began);
        self.serve(port, nic);
    }

    fn receive<N: Nic<Roce<C>>>(
        &mut self,
        port: u32,
        packet: Packet<Header<C::Telemetry>>,
        nic: &mut N,
    ) {
        match packet.header.kind {
            Kind::Data { at, payload, size } => self.data(port, packet, (at, payload, size), nic),
            Kind::Ack { expected, marked } => {
                self.acknowledged(packet.header, (expected, marked, None), nic);
            }
            Kind::Nack {
                expected,
                marked,
                arrived,
            } => {
                self.acknowledged(packet.header, (expected, marked, Some(arrived)), nic);
            }
            Kind::Notification => {
                let Header {
                    flow,
                    left,
                    telemetry,
                    ..
                } = packet.header;
                if let Some(sending) = self.sending.get_mut(&flow) {
                    (sending.control).on_notification(nic.now(), left, &telemetry);
                    let port = sending.port;
                    self.schedule(flow, port, nic.now());
                    self.serve(port, nic);
                }
            }
        }
    }

    fn timer<N: Nic<Roce<C>>>(&mut self, timer: Timer, nic: &mut N) {
        let now = nic.now();
        match timer {
            Timer::Pace(port) => self.serve(port, nic),
            Timer::Rto(id) => {
                // unless another goes off sooner now
                let sending = self
                    .sending
                    .get_mut(&id)
                    .filter(|sending| sending.wake == now);
                let Some((sending, rto)) = sending.and_then(|sending| {
                    let rto = sending.rto(&self.config)?;
                    Some((sending, rto))
                }) else {
                    return;
                };
                let port = sending.port;
                let flight = sending.next > sending.unacknowledged;
                let due = sending.due(rto);
                let expired = flight && due <= now;
                if expired {
                    sending.timeouts += 1;
                    sending.progress = now;
                    sending.recover(&self.config, nic);
                }
                sending.wake = if flight && !expired { due } else { now + rto };
                nic.timer(sending.wake - now, Timer::Rto(id));
                if expired {
                    self.schedule(id, port, now);
                    self.serve(port, nic);
                }
            }
        }
    }

    fn pause_changed<N: Nic<Roce<C>>>(&mut self, port: u32, _: u8, nic: &mut N) {
        if self.config.classes > 1 && (port as usize) < self.ports.len() {
            self.serve(port, nic);
        }
    }

    fn port_idle<N: Nic<Roce<C>>>(&mut self, port: u32, nic: &mut N) {
        self.ports[port as usize].busy = false;
        self.serve(port, nic);
    }
}

impl<T> Header<T> {
    pub fn is_data(&self) -> bool {
        matches!(self.kind, Kind::Data { .. })
    }

    /// of what a switch sends to the sender of this one. its congestion control gets
    /// `telemetry`
    pub fn notification(&self, telemetry: T) -> Header<T> {
        Header {
            src: self.src,
            flow: self.flow,
            kind: Kind::Notification,
            left: self.left,
            telemetry,
        }
    }
}

impl<T: TelemetryHeader> TelemetryHeader for Header<T> {
    #[inline(always)]
    fn add_hop(&mut self, port: u64, hop: &Hop) {
        if let Kind::Data { .. } = self.kind {
            self.telemetry.add_hop(port, hop);
        }
    }
}
