//! ConWeave (Song et al., SIGCOMM 2023). the ToR of the sender measures the RTT of a flow
//! epoch after epoch, and moves the flow to another path when a reply is late. the ToR of the
//! receiver holds what comes over the new path until the TAIL, the last packet over the old
//! one, has arrived, so that hosts see everything in order.
//! a flow is what has the same addresses and entropy value. a path is the choice of a port at
//! each switch on the way.
//! simplified: packets that are held take no room in the buffer that the queues share

use super::{Asic, PacketOf, Program, Stages};
use crate::kernel::{Duration, Time};
use crate::model::directory::Source;
use crate::model::host::{MessageHandler, Transport};
use crate::model::packet::{Address, Ecn, Headers, Packet, SwitchId};
use std::collections::BTreeMap;
use std::convert::Infallible;

/// `presets::conweave_ns3_236a801` has those of its authors
#[derive(Clone, Copy, Debug)]
pub struct Config {
    /// what is balanced, one bit per traffic class. other classes, such as that of ACKs, go
    /// by ECMP
    pub classes: u32,
    /// from one ToR to another. in a leaf-spine fabric, its spines
    pub paths: u32,
    /// theta_reply: an RTT_REPLY that takes longer is late
    pub reply: Duration,
    /// theta_inactive: after a pause this long nothing of a flow is under way, and it can
    /// take another path at once
    pub inactive: Duration,
    /// theta_path_busy: no flow moves to a path for this long after a mark on it
    pub path_busy: Duration,
    /// theta_resume_extra: held packets wait for a TAIL this much longer than it should take
    pub resume_extra: Duration,
    /// theta_resume_default: and this long if nothing of the epoch came over the old path
    pub resume_default: Duration,
    /// of what the ToRs send each other
    pub control_class: u8,
    pub control_size: u32,
}

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Debug)]
pub struct FlowKey {
    src: Address,
    dst: Address,
    entropy: u32,
}

impl FlowKey {
    fn of<H>(packet: &Packet<H>) -> FlowKey {
        FlowKey {
            src: packet.src,
            dst: packet.dst,
            entropy: packet.entropy,
        }
    }
}

/// what the ToR of the sender writes into a packet
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct Tag {
    kind: Kind,
    epoch: u64,
    path: u32,
    /// of `path`, what the switches ahead have to choose
    ahead: u32,
    sent: Time,
}

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
enum Kind {
    /// RTT_REQUEST, the first packet of an epoch
    First,
    Data,
    Tail,
    /// over the new path, after the TAIL that was sent then
    Rerouted(Time),
}

/// to the ToR of the sender
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct Message {
    flow: FlowKey,
    signal: Signal,
}

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
enum Signal {
    RttReply {
        epoch: u64,
    },
    /// the TAIL has arrived
    Clear {
        epoch: u64,
    },
    /// a packet came marked
    Notify {
        path: u32,
    },
}

/// none goes to a host
impl<T: Transport> MessageHandler<Message> for T {}

/// a flow at the ToR of its sender
#[derive(Clone, Debug)]
struct Sending {
    active: Time,
    epoch: u64,
    path: u32,
    /// theta_reply after the RTT_REQUEST. none once the reply is in, or the TAIL out
    cutoff: Option<Time>,
    /// the TAIL of this epoch was sent then
    tail: Option<Time>,
    /// the next packet begins an epoch
    stable: bool,
}

/// a flow at the ToR of its receiver
#[derive(Clone)]
struct Receiving<H> {
    active: Time,
    epoch: u64,
    /// no TAIL of this epoch is to be waited for any more
    rerouted: bool,
    /// the last packet of this epoch over the old path: when it left the other ToR, and when
    /// it came
    old: Option<(Time, Time)>,
    /// when the last known TAIL left the other ToR
    tail: Time,
    held: Vec<Packet<Headers<H, Option<Tag>, Message>>>,
    /// T_resume, and when a timer looks at it
    resume: Time,
    timer: Option<Time>,
}

/// since the start of the run, at one switch
#[derive(Clone, Copy, PartialEq, Eq, Default, Debug)]
pub struct Counts {
    /// flows moved to another path: TAILs sent
    pub rerouted: u64,
    /// packets held
    pub held: u64,
    /// times that held packets went on after a TAIL, and at T_resume
    pub cleared: u64,
    pub timed_out: u64,
}

#[derive(Clone)]
pub struct ConWeave<H> {
    config: Config,
    /// the last one begun here. no two of a switch have the same number: a flow that was
    /// forgotten and begins anew has not gone back
    epoch: u64,
    sending: Flows<Sending>,
    receiving: Flows<Receiving<H>>,
    /// by the ToR it leads to, until when a path is busy
    busy: BTreeMap<(SwitchId, u32), Time>,
    counts: Counts,
}

/// state per flow. forgets flows that have paused for twice `inactive`
#[derive(Clone)]
struct Flows<F> {
    flows: BTreeMap<FlowKey, F>,
    /// looks for them when it has grown to this
    full: usize,
}

impl<F> Flows<F> {
    fn new() -> Flows<F> {
        Flows {
            flows: BTreeMap::new(),
            full: 64,
        }
    }

    fn get(&mut self, key: FlowKey, over: impl Fn(&F) -> bool, new: impl FnOnce() -> F) -> &mut F {
        if self.flows.len() >= self.full {
            self.flows
                .retain(|other, flow| *other == key || !over(flow));
            self.full = (2 * self.flows.len()).max(64);
        }
        self.flows.entry(key).or_insert_with(new)
    }
}

impl<H: Clone> ConWeave<H> {
    pub fn new(config: Config) -> ConWeave<H> {
        assert!(config.paths > 0, "a flow needs a path");
        ConWeave {
            config,
            epoch: 0,
            sending: Flows::new(),
            receiving: Flows::new(),
            busy: BTreeMap::new(),
            counts: Counts::default(),
        }
    }

    pub fn counts(&self) -> Counts {
        self.counts
    }

    /// the flows of which packets are held now: to which host, how many and their bytes
    pub fn held(&self) -> impl Iterator<Item = (Address, usize, u64)> {
        let held = |(key, flow): (&FlowKey, &Receiving<H>)| {
            let bytes = flow.held.iter().map(|packet| u64::from(packet.bytes));
            (!flow.held.is_empty()).then(|| (key.dst, flow.held.len(), bytes.sum()))
        };
        self.receiving.flows.iter().filter_map(held)
    }

    /// at the ToR of the sender
    fn depart<X: Asic<H, Self>>(&mut self, mut packet: PacketOf<H, Self>, asic: &mut X) {
        let (now, config) = (asic.now(), self.config);
        let over = |flow: &Sending| now - flow.active > config.inactive.times(2);
        let mut new = false;
        let flow = self.sending.get(FlowKey::of(&packet), over, || {
            new = true;
            Sending {
                active: now,
                epoch: 0,
                path: 0,
                cutoff: None,
                tail: None,
                stable: false,
            }
        });
        let paused = new || now - flow.active > config.inactive;
        flow.active = now;
        let late = flow.cutoff.is_some_and(|cutoff| cutoff < now);
        // of two paths at random the first that is not busy, if one is not
        let mut other = flow.path;
        if paused || late && !flow.stable {
            let picks = [(); 2].map(|()| asic.random().below(config.paths.into()) as u32);
            let busy = |path: &u32| {
                let until = self.busy.get(&(packet.dst.switch(), *path));
                until.is_some_and(|until| *until > now)
            };
            let free = picks.iter().find(|path| !busy(path));
            other = *free.unwrap_or(if new { &picks[0] } else { &flow.path });
        }
        let kind = if paused || flow.stable {
            self.epoch += 1;
            if paused {
                flow.path = other;
            }
            *flow = Sending {
                active: now,
                epoch: self.epoch,
                path: flow.path,
                cutoff: Some(now + config.reply),
                tail: None,
                stable: false,
            };
            Kind::First
        } else if late {
            (flow.cutoff, flow.tail) = (None, Some(now));
            self.counts.rerouted += u64::from(other != flow.path);
            Kind::Tail
        } else {
            flow.tail.map_or(Kind::Data, Kind::Rerouted)
        };
        let tag = Tag {
            kind,
            epoch: flow.epoch,
            path: flow.path,
            ahead: flow.path,
            sent: now,
        };
        if kind == Kind::Tail {
            flow.path = other;
        }
        if let Some((_, shim)) = packet.header.transport() {
            *shim = Some(tag);
        }
        self.pass(packet, asic);
    }

    /// along the path in its tag
    fn pass<X: Asic<H, Self>>(&mut self, mut packet: PacketOf<H, Self>, asic: &mut X) {
        let hops = asic.next_hops(packet.dst);
        let choices = hops.len() as u32;
        match packet.header.transport() {
            Some((_, Some(tag))) if choices > 0 => {
                let port = hops[(tag.ahead % choices) as usize];
                tag.ahead /= choices;
                asic.send(port, packet);
            }
            _ => asic.forward(packet),
        }
    }

    /// at the ToR of the receiver
    fn arrive<X: Asic<H, Self>>(&mut self, tag: Tag, packet: PacketOf<H, Self>, asic: &mut X) {
        let (now, config, key) = (asic.now(), self.config, FlowKey::of(&packet));
        let over = |flow: &Receiving<H>| {
            flow.held.is_empty() && now - flow.active > config.inactive.times(2)
        };
        let flow = self.receiving.get(key, over, || Receiving {
            active: now,
            epoch: 0,
            rerouted: false,
            old: None,
            tail: Time::ZERO,
            held: Vec::new(),
            resume: Time::ZERO,
            timer: None,
        });
        flow.active = now;
        if tag.epoch < flow.epoch {
            return asic.forward(packet);
        }
        if tag.epoch > flow.epoch {
            (flow.epoch, flow.rerouted, flow.old) = (tag.epoch, false, None);
        }
        let mut reply = |signal| answer(config, Message { flow: key, signal }, asic);
        if packet.ecn == Ecn::Ce {
            reply(Signal::Notify { path: tag.path });
        }
        let epoch = tag.epoch;
        match tag.kind {
            Kind::First => reply(Signal::RttReply { epoch }),
            Kind::Tail => reply(Signal::Clear { epoch }),
            Kind::Data | Kind::Rerouted(_) => {}
        }
        match tag.kind {
            Kind::Rerouted(tail) => flow.tail = tail,
            Kind::First | Kind::Data | Kind::Tail => flow.old = Some((tag.sent, now)),
        }
        let early = matches!(tag.kind, Kind::Rerouted(_)) && !flow.rerouted;
        // the first packet to be held sets the timer, and later ones over the old path do
        let waits = early == flow.held.is_empty();
        if early {
            self.counts.held += 1;
            flow.held.push(packet);
        } else {
            asic.forward(packet);
        }
        if tag.kind == Kind::Tail {
            self.counts.cleared += u64::from(!flow.held.is_empty());
            flow.release(asic);
        } else if waits {
            let expected = match flow.old {
                Some((sent, came)) if flow.tail > sent => came + (flow.tail - sent),
                Some((_, came)) => came,
                None => now + config.resume_default,
            };
            flow.resume = expected + config.resume_extra;
            flow.wait(key, &mut self.counts, asic);
        }
    }
}

/// `message` on its way to the ToR of its flow's sender
fn answer<H: Clone, X: Asic<H, ConWeave<H>>>(config: Config, message: Message, asic: &mut X) {
    let count = asic.next_hops(message.flow.src).len() as u64;
    if count > 0 {
        let pick = asic.random().below(count) as usize;
        let port = asic.next_hops(message.flow.src)[pick];
        asic.send_message(port, config.control_class, config.control_size, message);
    }
}

impl<H: Clone> Receiving<H> {
    fn release<X: Asic<H, ConWeave<H>>>(&mut self, asic: &mut X) {
        self.rerouted = true;
        for packet in self.held.drain(..) {
            asic.forward(packet);
        }
    }

    /// holds packets until `resume`
    fn wait<X: Asic<H, ConWeave<H>>>(&mut self, key: FlowKey, counts: &mut Counts, asic: &mut X) {
        let now = asic.now();
        if self.resume <= now {
            counts.timed_out += 1;
            self.release(asic);
        } else if self.timer.is_none_or(|timer| timer > self.resume) {
            self.timer = Some(self.resume);
            asic.timer(self.resume - now, key);
        }
    }
}

impl<H: Clone> Program<H> for ConWeave<H> {
    /// none outside the way from ToR to ToR, and for what is not balanced
    type Shim = Option<Tag>;
    type Message = Message;
    /// packets of this flow may have to be held no longer
    type Timer = FlowKey;
    type Input = Infallible;
    type Record = Infallible;
    type PortState = ();

    const STAGES: Stages = Stages::Pipelines;

    fn ingress<X: Asic<H, Self>>(&mut self, _: u32, mut packet: PacketOf<H, Self>, asic: &mut X) {
        let here = asic.switch();
        let tag = packet.header.transport().and_then(|(_, tag)| *tag);
        match tag {
            Some(tag) if packet.dst.switch() == here => self.arrive(tag, packet, asic),
            Some(_) => self.pass(packet, asic),
            None if packet.src.switch() == here
                && packet.dst.switch() != here
                && self.config.classes >> packet.class & 1 == 1 =>
            {
                self.depart(packet, asic)
            }
            None => asic.forward(packet),
        }
    }

    fn message<X: Asic<H, Self>>(&mut self, _: Source, message: Message, asic: &mut X) {
        let (now, key) = (asic.now(), message.flow);
        if key.src.switch() != asic.switch() {
            return answer(self.config, message, asic);
        }
        if let Signal::Notify { path } = message.signal {
            let until = now + self.config.path_busy;
            self.busy.insert((key.dst.switch(), path), until);
            return;
        }
        let Some(flow) = self.sending.flows.get_mut(&key) else {
            return;
        };
        flow.stable |= match message.signal {
            Signal::RttReply { epoch } => {
                epoch == flow.epoch && flow.cutoff.is_some_and(|cutoff| now < cutoff)
            }
            Signal::Clear { epoch } => epoch == flow.epoch && flow.tail.is_some(),
            Signal::Notify { .. } => false,
        };
    }

    fn timer<X: Asic<H, Self>>(&mut self, key: FlowKey, asic: &mut X) {
        if let Some(flow) = self.receiving.flows.get_mut(&key)
            && flow.timer == Some(asic.now())
        {
            flow.timer = None;
            if !flow.held.is_empty() {
                flow.wait(key, &mut self.counts, asic);
            }
        }
    }
}
