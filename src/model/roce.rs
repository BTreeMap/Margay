//! RoCEv2, reliable connections: a flow is a queue pair, sent at a rate that congestion
//! control sets, go-back-N after a NACK or a timeout. a host with several ports sends each
//! flow on one of those that lead to the receiver, by its id.
//! simplified: an ACK says that a packet arrived marked, where a NIC sends a CNP of its own

pub mod control;
pub mod dcqcn;
pub mod dctcp;
pub mod hpcc;
pub mod powertcp;
pub mod swift;
pub mod timely;

use super::directory::HostId;
use super::host::{Flow, Nic, Transport};
use super::packet::{Address, Ecn, Packet, Trim};
use super::program::Hop;
use super::program::telemetry::TelemetryHeader;
use crate::kernel::{Duration, Time};
use control::{Feedback, RateControl};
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
    pub class: u8,
    pub ack_class: u8,
    /// a receiver acknowledges once this many payload bytes have come since the last ACK,
    /// and at the end of a flow. 1 for every packet. keep it within the window: a sender
    /// whose window is closed waits for an ACK, and none comes before the RTO
    pub ack_every: u64,
    /// minimum time between two NACKs for the same byte
    pub nack_interval: Duration,
    /// nothing newly acknowledged for this long: back to the first byte that is not.
    /// without it a flow that loses its last packet never ends
    pub rto: Option<Duration>,
    /// an ACK that changes the rate moves the packet that waits. without it the gap after a
    /// packet is what the rate was as it left
    pub reschedule: bool,
}

/// `C`: congestion control. each flow has a clone
#[derive(Clone)]
pub struct Roce<C: RateControl> {
    config: Config,
    control: C,
    sending: BTreeMap<u32, Sending<C>>,
    ports: Vec<Serving>,
    receiving: BTreeMap<(HostId, u32), Receiving>,
    /// flows that have arrived, by their size: a packet that comes again is acknowledged
    arrived: BTreeMap<(HostId, u32), u64>,
}

#[derive(Clone)]
struct Sending<C> {
    flow: Flow,
    began: Time,
    /// first byte not acknowledged, and the next to send
    unacknowledged: u64,
    next: u64,
    control: C,
    /// the last packet: when it left, its bytes, and the gap its rate asked for
    last: (Time, u32, Duration),
    /// when an ACK last said something new
    progress: Time,
    /// where the flow goes, and from which port
    dst: Address,
    port: u32,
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
}

#[derive(Clone, Default)]
struct Receiving {
    /// next byte in order
    expected: u64,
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
    /// the same, after a gap
    Nack { expected: u64, marked: bool },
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
    Done {
        flow: u32,
        dst: HostId,
        size: u64,
        /// flow completion time: from `Transport::start` to the last ACK
        fct: Duration,
    },
    /// a NACK or a timeout sent the flow back to byte `to`
    WentBack { flow: u32, to: u64 },
}

impl<C: RateControl> Roce<C> {
    pub fn new(config: Config, control: C) -> Roce<C> {
        assert!(config.mss > 0 && config.ack_every > 0);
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

    /// notes when a flow of `port` may send, after an event that may have changed it
    fn schedule(&mut self, id: u32, port: u32, now: Time) {
        let sending = self.sending.get_mut(&id).expect("a flow not done with");
        let at = match sending.may_send() {
            true => sending.paced(now, self.config.reschedule),
            false => Time::MAX,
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
        // the flows after the one served last, then the others and that one
        let turn = serving.turn;
        let next = serving.flows.partition_point(|flow| flow.0 <= turn);
        let (last, first) = serving.flows.split_at(next);
        let mut turns = first.iter().chain(last);
        if let Some((id, _)) = turns.find(|flow| flow.1 <= now) {
            let id = *id;
            (serving.turn, serving.busy) = (id, true);
            self.send(id, port, nic);
            self.schedule(id, port, now);
            return nic.notify_idle(port);
        }
        let at = serving.flows.iter().map(|flow| flow.1).min();
        if let Some(at) = at.filter(|at| *at < Time::MAX)
            && serving.wake.is_none_or(|wake| wake > at || wake <= now)
        {
            serving.wake = Some(at);
            nic.timer(at - now, Timer::Pace(port));
        }
    }

    fn send<N: Nic<Roce<C>>>(&mut self, id: u32, port: u32, nic: &mut N) {
        let Config {
            mss, header, class, ..
        } = self.config;
        let sending = self.sending.get_mut(&id).expect("picked");
        let Sending { flow, next, .. } = *sending;
        let payload = (flow.size - next).min(mss.into()) as u32;
        let packet = Packet {
            dst: sending.dst,
            src: nic.address(port),
            bytes: header + payload,
            entropy: id,
            rank: 0,
            class,
            ecn: Ecn::Ect,
            trim: Trim::Never,
            header: Header {
                src: nic.host(),
                flow: id,
                kind: Kind::Data {
                    at: next,
                    payload,
                    size: flow.size,
                },
                left: nic.now(),
                telemetry: C::Telemetry::default(),
            },
        };
        sending.next += u64::from(payload);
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
        if at > state.expected {
            let again = state.nack.is_some_and(|(byte, sent)| {
                byte == state.expected && now < sent + self.config.nack_interval
            });
            if !again {
                state.nack = Some((state.expected, now));
                let kind = Kind::Nack {
                    expected: state.expected,
                    marked: std::mem::take(&mut state.marked),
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
        (expected, marked, gap): (u64, bool, bool),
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
        if sending.unacknowledged == sending.flow.size {
            let Sending { flow, began, .. } = *sending;
            self.sending.remove(&id);
            let serving = &mut self.ports[port as usize];
            if let Ok(place) = serving.find(id) {
                serving.flows.remove(place);
            }
            nic.record(|| Record::Done {
                flow: flow.id,
                dst: flow.dst,
                size: flow.size,
                fct: now - began,
            });
            return nic.sent(flow);
        }
        if gap {
            sending.go_back(nic);
        }
        sending.control.on_ack(&Feedback {
            now,
            acknowledged: sending.unacknowledged,
            next: sending.next,
            marked,
            rtt: now - header.left,
            telemetry: &header.telemetry,
        });
        self.schedule(id, port, now);
        self.serve(port, nic);
    }
}

impl<C: RateControl> Sending<C> {
    /// has bytes left, and its window is open
    fn may_send(&self) -> bool {
        let flight = self.next - self.unacknowledged;
        self.next < self.flow.size && (self.control.window()).is_none_or(|window| flight < window)
    }

    /// when its rate lets it send the next packet
    fn paced(&mut self, now: Time, reschedule: bool) -> Time {
        let (left, bytes, gap) = self.last;
        match reschedule {
            true => left + self.control.rate(now).time(bytes.into()),
            false => left + gap,
        }
    }

    fn go_back<N: Nic<Roce<C>>>(&mut self, nic: &mut N) {
        self.next = self.unacknowledged;
        self.control.on_loss(nic.now());
        let (flow, to) = (self.flow.id, self.next);
        nic.record(|| Record::WentBack { flow, to });
    }
}

impl<C: RateControl> Transport for Roce<C> {
    type Header = Header<C::Telemetry>;
    type Timer = Timer;
    type Record = Record;

    fn start<N: Nic<Roce<C>>>(&mut self, flow: Flow, nic: &mut N) {
        self.ports.resize(nic.ports() as usize, Serving::default());
        let (dst, directory) = (flow.dst, nic.directory());
        let ports = || directory.ports(nic.host(), dst);
        assert!(ports().count() > 0, "no host {} to send to", dst.0);
        let port = ports()
            .nth(flow.id as usize % ports().count())
            .expect("one of them");
        let dst = directory.address(dst, port).expect("both have it");
        let began = nic.now();
        let sending = Sending {
            flow,
            began,
            unacknowledged: 0,
            next: 0,
            control: self.control.clone(),
            last: (began, 0, Duration::ZERO),
            progress: began,
            dst,
            port,
        };
        self.sending.insert(flow.id, sending);
        if let Some(rto) = self.config.rto {
            nic.timer(rto, Timer::Rto(flow.id));
        }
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
                self.acknowledged(packet.header, (expected, marked, false), nic);
            }
            Kind::Nack { expected, marked } => {
                self.acknowledged(packet.header, (expected, marked, true), nic);
            }
        }
    }

    fn timer<N: Nic<Roce<C>>>(&mut self, timer: Timer, nic: &mut N) {
        let now = nic.now();
        match timer {
            Timer::Pace(port) => self.serve(port, nic),
            Timer::Rto(id) => {
                let (Some(rto), Some(sending)) = (self.config.rto, self.sending.get_mut(&id))
                else {
                    return;
                };
                let port = sending.port;
                let flight = sending.next > sending.unacknowledged;
                let due = sending.progress.max(sending.last.0) + rto;
                if flight && due <= now {
                    sending.go_back(nic);
                    sending.progress = now;
                    nic.timer(rto, Timer::Rto(id));
                    self.schedule(id, port, now);
                    return self.serve(port, nic);
                }
                let wait = if flight { due - now } else { rto };
                nic.timer(wait, Timer::Rto(id));
            }
        }
    }

    fn port_idle<N: Nic<Roce<C>>>(&mut self, port: u32, nic: &mut N) {
        self.ports[port as usize].busy = false;
        self.serve(port, nic);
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
