//! the sending end of a link: one queue per traffic class, strict priority or deficit round
//! robin between them, one packet on the wire at a time.
//! simplified: every packet has the same preamble and IFG, where real ports align packets to
//! 8 bytes and let the IFG vary around 12

use super::packet::{Control, Descriptor, Ecn, Frame, Trim};
use super::program::Hop;
use super::random::Random;
use super::scheduler::{Scheduler, Shaper};
use super::{Loss, Wire};
use crate::kernel::{Duration, OutEdge, Slot, Time};
use std::collections::VecDeque;
use std::num::NonZeroU64;

/// a packet at a switch or in a queue, and where its headers are in the store of the run
#[derive(Clone, Copy, Debug)]
pub(super) struct Queued {
    pub(super) packet: Descriptor,
    pub(super) headers: Slot,
}

/// propagation delay of `metres` of fiber or copper: 5 ns a metre
pub const fn cable(metres: u64) -> Duration {
    Duration::from_ns(5).times(metres)
}

/// link speed. kept as the time of one byte, so a serialization delay is whole picoseconds
#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash)]
pub struct Speed(Duration);

impl Speed {
    /// panics unless a byte takes whole picoseconds: `gbps` must divide 8,000
    pub const fn gbps(gbps: u64) -> Speed {
        assert!(
            gbps > 0 && 8_000 % gbps == 0,
            "a byte must take whole picoseconds"
        );
        Speed(Duration::from_ps(8_000 / gbps))
    }

    /// panics unless a byte takes whole picoseconds: `mbps` must divide 8,000,000
    pub const fn mbps(mbps: u64) -> Speed {
        assert!(
            mbps > 0 && 8_000_000 % mbps == 0,
            "a byte must take whole picoseconds"
        );
        Speed(Duration::from_ps(8_000_000 / mbps))
    }

    /// for a speed that is no whole number of Mb/s, or at which a byte takes no whole
    /// number of picoseconds: the caller rounds
    pub const fn per_byte(time: Duration) -> Speed {
        Speed(time)
    }

    /// serialization delay of one byte
    pub const fn byte(self) -> Duration {
        self.0
    }

    /// serialization delay of `bytes`
    pub const fn time(self, bytes: u64) -> Duration {
        self.0.times(bytes)
    }
}

/// one direction of a link
#[derive(Clone, Copy, Debug)]
pub struct Link {
    pub speed: Speed,
    /// bytes before each packet: 8 in Ethernet
    pub preamble: u32,
    /// inter-frame gap in bytes: 12 in Ethernet
    pub ifg: u32,
    /// propagation delay. `Network` adds the latency of a switch at the far end
    pub delay: Duration,
    pub loss: LossModel,
}

impl Link {
    /// loses nothing, and has nothing between two packets. `presets::ieee_802_3dj_2026` has
    /// Ethernet
    pub const fn new(speed: Speed, delay: Duration) -> Link {
        Link {
            speed,
            preamble: 0,
            ifg: 0,
            delay,
            loss: LossModel::None,
        }
    }
}

/// packets a link loses. simplified: by packet, whatever its length, where bit errors
/// lose long packets more often
#[derive(Clone, Copy, PartialEq, Eq, Default, Debug)]
#[non_exhaustive]
pub enum LossModel {
    #[default]
    None,
    /// every packet whose count on this link is a multiple of this
    Every(NonZeroU64),
    /// each packet by itself, with this chance in 2^32
    Bernoulli(u32),
    /// the same with link layer retry (UE 1.1, 5.1): a packet that is lost goes again
    /// `turnaround` after its last bit, and all after it wait. `turnaround`: propagation
    /// both ways and what the two ends take.
    /// simplified: what waits has not left its queue, where a switch has sent it in vain and
    /// keeps a copy. a control ordered set takes no time, and none is lost
    LinkLayerRetry { chance: u32, turnaround: Duration },
}

impl LossModel {
    /// whether packet number `count` of the link is lost on it
    #[inline(always)]
    pub(super) fn corrupts(self, count: u64, random: &mut Random) -> bool {
        match self {
            LossModel::None | LossModel::LinkLayerRetry { .. } => false,
            LossModel::Every(nth) => count.is_multiple_of(nth.get()),
            LossModel::Bernoulli(chance) => random.below(1 << 32) < u64::from(chance),
        }
    }
}

impl From<Link> for [Link; 2] {
    fn from(link: Link) -> [Link; 2] {
        [link, link]
    }
}

/// queue of one traffic class at a port
#[derive(Clone, Copy, Debug)]
pub struct Queue {
    /// buffer size in bytes. the packet on the wire counts until its last bit has left
    pub size: u64,
    pub marking: Option<Marking>,
    /// without it a packet that does not fit is dropped
    pub trimming: Option<Trimming>,
    pub discipline: QueueDiscipline,
    /// without it the class goes by strict priority: after those before it, and before those
    /// after it. classes next to each other that have one share their place, and take turns
    pub round_robin: Option<RoundRobin>,
    /// a class that has to wait for its shaper lets those after it go
    pub shaper: Option<Shaper>,
}

impl Queue {
    /// drops at its tail, and does nothing else
    pub const fn new(size: u64) -> Queue {
        Queue {
            size,
            marking: None,
            trimming: None,
            discipline: QueueDiscipline::Fifo,
            round_robin: None,
            shaper: None,
        }
    }
}

/// what a class sends in its turn
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
#[non_exhaustive]
pub enum RoundRobin {
    /// a packet
    Packet,
    /// this many bytes on average: deficit round robin (Shreedhar and Varghese, SIGCOMM 1995)
    Deficit(u32),
}

/// which packet of a queue is sent next, and which is dropped when it is full
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
#[non_exhaustive]
pub enum QueueDiscipline {
    /// first in, first out, and the arrival is dropped
    Fifo,
    /// by `Packet::rank` (Alizadeh et al., SIGCOMM 2013): the packet of least rank names a
    /// flow, and the first packet here of that flow is sent. the packet of greatest rank is
    /// dropped. packets are of one flow if they have the same addresses and entropy value
    Pfabric,
}

/// ECN marking by queue length in bytes: no packet at `kmin` or below, every packet above
/// `kmax`, and between them with a probability that rises from 0 to `pmax`
#[derive(Clone, Copy, Debug)]
pub struct Marking {
    pub kmin: u64,
    pub kmax: u64,
    /// in parts per million
    pub pmax: u32,
    pub at: MarkAt,
    /// a port that faces a host marks too. without it a mark says that another path would
    /// have been better, as MRC has it
    pub last_hop: bool,
}

impl Marking {
    /// `pmax` of 1: with `kmin == kmax`, the step of DCTCP
    pub const ALWAYS: u32 = 1_000_000;
}

/// which queue length decides a mark
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
#[non_exhaustive]
pub enum MarkAt {
    /// what the packet finds, as DCTCP
    Enqueue,
    /// what the packet leaves behind, as Ultra Ethernet
    Dequeue,
    /// what the packet finds in all classes together: ECN per port, not per queue
    Port,
}

/// packet trimming: a packet that does not fit is cut to its header
#[derive(Clone, Copy, Debug)]
pub struct Trimming {
    /// bytes left
    pub bytes: u32,
    /// traffic class of the trimmed packet
    pub class: u8,
    /// half the time, cut the newest packet queued and queue the arrival in its place.
    /// without it the first flows to fill a queue keep it
    pub newest: bool,
    /// a port that faces a host says so in what it trims: `Trim::TrimmedLastHop`
    pub last_hop: bool,
}

/// what becomes of the packets at a port whose link is down: those queued as it goes down,
/// and those that come meanwhile
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
#[non_exhaustive]
pub enum WhileDown {
    Hold,
    Drop,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Admission {
    /// on the wire or queued
    Accepted,
    /// queued without its payload
    Trimmed,
    Dropped,
}

#[derive(Clone, Copy, PartialEq, Eq, Default, Debug)]
pub struct PortCounters {
    /// packets put on the wire, and their bytes: once each, also with link layer retry
    pub packets: u64,
    pub bytes: u64,
    /// packets marked CE
    pub marked: u64,
    pub trimmed: u64,
    pub dropped: u64,
    /// packets the link corrupted. with link layer retry they went again
    pub corrupted: u64,
    /// pause frames that stopped a class of this port
    pub pauses: u64,
}

/// takes a link down for what a port sends
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
#[non_exhaustive]
pub enum Outage {
    /// a fault: packets are lost. where several overlap, the link is down until all have ended
    CableCut { until: Time },
    /// a command, or loss of signal. each takes the place of the one before, and one that
    /// ends no later than now ends that. a cable that is cut stays so
    Disabled { until: Time, packets: WhileDown },
}

impl Outage {
    /// what is queued as this begins is lost
    pub(super) fn drops(self, now: Time) -> bool {
        match self {
            Outage::CableCut { until } => until > now,
            Outage::Disabled { until, packets } => until > now && packets == WhileDown::Drop,
        }
    }
}

/// what keeps the link of a port down
#[derive(Clone, Copy)]
struct Down {
    /// `free_at` of the port, but for the outage
    wire: Time,
    cut: Time,
    disabled: (Time, WhileDown),
}

impl Down {
    fn until(&self) -> Time {
        self.disabled.0.max(self.cut)
    }

    fn drops(&self, now: Time) -> bool {
        let (until, packets) = self.disabled;
        now < self.cut || now < until && packets == WhileDown::Drop
    }
}

/// what few ports have
#[derive(Clone, Default)]
struct Rare {
    /// where a class takes turns or has a shaper
    scheduler: Option<Scheduler>,
    /// none if the link was never down
    down: Option<Down>,
}

/// one traffic class
#[derive(Clone)]
struct Class {
    packets: VecDeque<Queued>,
    /// their bytes
    bytes: u64,
    /// no packet is marked that finds fewer bytes than this as it is queued, and none that
    /// leaves fewer behind
    unmarked: (u64, u64),
    config: Queue,
}

impl Class {
    fn new(config: &Queue) -> Class {
        let never = u64::MAX;
        let unmarked = config.marking.map_or((never, never), |marking| {
            let above = marking.kmin.saturating_add(1);
            match marking.at {
                MarkAt::Enqueue => (above, never),
                MarkAt::Dequeue => (never, above),
                // what the class has does not say it
                MarkAt::Port => (0, never),
            }
        });
        Class {
            packets: VecDeque::new(),
            bytes: 0,
            unmarked,
            config: *config,
        }
    }
}

/// puts packets on the wire, one at a time. in the order of the fields: what every packet
/// needs is next to each other
#[repr(C)]
#[derive(Clone)]
struct Transmitter {
    /// when it may next send: the packet on the wire has left, ifg included, and the
    /// link is up
    free_at: Time,
    /// when the last bit of the packet on the wire leaves, its bytes and its class. it holds
    /// its place in the class until then
    until: Time,
    on_wire: u32,
    class: u8,
    /// the far end is a host
    faces_host: bool,
    /// of the port
    number: u32,
    /// bytes of a packet the far end waits for before it acts on the packet
    head: u32,
    /// what the ifg takes
    gap: Duration,
    counters: PortCounters,
    link: Link,
    random: Random,
}

#[repr(C)]
#[derive(Clone)]
pub struct Port {
    tx: Transmitter,
    /// `tx_done` is to be called when `tx` may next send
    armed: bool,
    /// bit `c`: class `c` has packets queued
    waiting: u32,
    /// bit `c`: class `c` may not send, since the far end has paused it. always set for a
    /// class with a shaper, of which `scheduler` knows more
    held: u32,
    /// bytes queued in all classes
    queued: u64,
    queues: Box<[Class]>,
    rare: Option<Box<Rare>>,
}

impl Transmitter {
    /// `behind`: bytes that stay queued
    #[inline(always)]
    fn transmit(
        &mut self,
        now: Time,
        (packet, headers): (&Descriptor, Slot),
        behind: u64,
        out: &mut impl Wire,
    ) {
        let hop = |packet: &Descriptor| Hop {
            now,
            port: self.number,
            speed: self.link.speed,
            class: packet.class(),
            bytes: packet.bytes(),
            trimmed: packet.trim().trimmed(),
            queue_length: behind,
            tx_bytes: self.counters.bytes,
        };
        out.departs(hop, packet, headers);
        let bytes = u64::from(packet.bytes());
        let (speed, preamble) = (self.link.speed, u64::from(self.link.preamble));
        let sent = speed.time(preamble + bytes);
        self.counters.packets += 1;
        self.counters.bytes += bytes;
        let (begins, whole) = match self.link.loss {
            LossModel::None => (now, true),
            _ => self.is_lossy(now, sent),
        };
        self.until = begins + sent;
        self.free_at = self.until + self.gap;
        (self.on_wire, self.class) = (packet.bytes(), packet.class());
        // a corrupted packet takes its time on the wire all the same
        if !whole {
            out.free(headers);
            return out.lost(now, || Loss::Corrupted {
                dst: packet.dst(),
                src: packet.src(),
                bytes: packet.bytes(),
            });
        }
        let heard = match packet.bytes() > self.head {
            true => begins + speed.time(preamble + u64::from(self.head)),
            false => self.until,
        };
        let (frame, headers) = (Frame::Packet(*packet), Some(headers));
        let times = (now, heard + self.link.delay);
        out.send(times, OutEdge(self.number), &frame, headers);
    }

    /// on a link that corrupts packets: when this one begins, which takes `sent`, after those
    /// that a retry repeats. and whether it gets through
    #[inline(never)]
    fn is_lossy(&mut self, now: Time, sent: Duration) -> (Time, bool) {
        let (loss, mut begins) = (self.link.loss, now);
        if let LossModel::LinkLayerRetry { chance, turnaround } = loss {
            while self.random.below(1 << 32) < u64::from(chance) {
                begins = begins + sent + turnaround;
                self.counters.corrupted += 1;
            }
        }
        let corrupt = loss.corrupts(self.counters.packets, &mut self.random);
        self.counters.corrupted += u64::from(corrupt);
        (begins, !corrupt)
    }
}

/// of a port at most: `held` has a bit for each
pub(super) const CLASSES: usize = u32::BITS as usize;

/// bytes of the first packet of a class
fn first(queues: &[Class]) -> impl Fn(usize) -> Option<u32> {
    |class| (queues[class].packets.front()).map(|queued| queued.packet.bytes())
}

impl Port {
    /// port `number` of its node, sending on the outgoing edge of that number
    pub fn new(number: u32, link: Link, queues: &[Queue], random: Random) -> Port {
        let mut trims = queues.iter().filter_map(|queue| queue.trimming);
        assert!(
            trims.all(|trimming| usize::from(trimming.class) < queues.len()),
            "trimmed packets need a queue of their class"
        );
        assert!(queues.len() <= CLASSES, "a port has 32 classes at most");
        assert!(
            queues.iter().all(|queue| {
                let strict = queue.round_robin.is_none() && queue.shaper.is_none();
                strict || queue.discipline == QueueDiscipline::Fifo
            }),
            "a class that takes turns or has a shaper is first in, first out"
        );
        assert!(
            (queues.iter()).all(|queue| queue.shaper.is_none() || queue.trimming.is_none()),
            "a class with a shaper does not trim"
        );
        let scheduler = Scheduler::new(queues);
        let tx = Transmitter {
            free_at: Time::ZERO,
            until: Time::ZERO,
            on_wire: 0,
            class: 0,
            faces_host: false,
            number,
            head: u32::MAX,
            gap: link.speed.time(link.ifg.into()),
            counters: PortCounters::default(),
            link,
            random,
        };
        Port {
            tx,
            armed: false,
            waiting: 0,
            held: scheduler.as_ref().map_or(0, Scheduler::shaped),
            queued: 0,
            queues: queues.iter().map(Class::new).collect(),
            rare: scheduler.map(|scheduler| {
                Box::new(Rare {
                    scheduler: Some(scheduler),
                    down: None,
                })
            }),
        }
    }

    /// whether `ports`, all of one node, have the numbers of their places
    pub(super) fn are_numbered<'a>(mut ports: impl Iterator<Item = &'a Port>) -> bool {
        (0..)
            .zip(&mut ports)
            .all(|(place, port)| port.tx.number == place)
    }

    /// the same port to an end that acts on a packet once `bytes` of it have arrived, as a
    /// switch that cuts through does. the end must send no faster than it receives
    pub fn cut_through(mut self, bytes: u32) -> Port {
        self.tx.head = bytes;
        self
    }

    /// the same port with a host at the far end
    pub fn facing_host(mut self) -> Port {
        self.tx.faces_host = true;
        self
    }

    fn scheduler(&mut self) -> Option<&mut Scheduler> {
        self.rare.as_mut()?.scheduler.as_mut()
    }

    fn down(&self) -> Option<&Down> {
        self.rare.as_ref()?.down.as_ref()
    }

    /// transmits a packet now if the port is idle, else queues, trims or drops it. `limit`:
    /// bytes that a queue of this class, which holds this many, may hold now
    #[inline(always)]
    pub(super) fn admit(
        &mut self,
        now: Time,
        (packet, headers): (&Descriptor, Slot),
        limit: impl Fn(u8, u64) -> u64,
        out: &mut impl Wire,
    ) -> Admission {
        let (class, bytes) = (packet.class(), packet.bytes());
        // checked while the port is idle too: a class it lacks is a mistake in the set-up,
        // and would otherwise show as drops under load
        assert!(
            usize::from(class) < self.queues.len(),
            "a packet of a class the port has no queue for"
        );
        if now >= self.tx.free_at
            && !self.armed
            && (!self.is_held(class) || self.passes(now, usize::from(class), bytes))
        {
            (self.tx).transmit(now, (packet, headers), self.queued, out);
            return Admission::Accepted;
        }
        if self.down().is_some_and(|down| down.drops(now)) {
            return self.lose(now, (packet, headers), out);
        }
        let queue = &self.queues[usize::from(class)];
        let size = queue.config.size.min(limit(class, queue.bytes));
        let found = self.found(now, class);
        if found < queue.unmarked.0 && found + u64::from(bytes) <= size {
            self.push(now, (packet, headers), out);
            return Admission::Accepted;
        }
        let packet = *packet;
        self.admit_with_care(now, Queued { packet, headers }, &limit, out)
    }

    /// where a queue may mark, or has no room
    fn admit_with_care(
        &mut self,
        now: Time,
        mut arrival: Queued,
        limit: &impl Fn(u8, u64) -> u64,
        out: &mut impl Wire,
    ) -> Admission {
        let (class, bytes) = (arrival.packet.class(), arrival.packet.bytes());
        let mut admission = Admission::Accepted;
        if !self.fits(now, (class, bytes), limit) {
            admission = self.make_room(now, &mut arrival, limit, out);
            if admission == Admission::Dropped {
                return self.lose(now, (&arrival.packet, arrival.headers), out);
            }
        }
        let found = self.found(now, arrival.packet.class());
        self.mark(now, MarkAt::Enqueue, found, &mut arrival.packet);
        self.push(now, (&arrival.packet, arrival.headers), out);
        admission
    }

    #[inline(always)]
    fn push(&mut self, now: Time, (packet, headers): (&Descriptor, Slot), out: &mut impl Wire) {
        let (class, bytes) = (packet.class(), packet.bytes());
        let queue = &mut self.queues[usize::from(class)];
        let packet = *packet;
        queue.packets.push_back(Queued { packet, headers });
        queue.bytes += u64::from(bytes);
        self.queued += u64::from(bytes);
        self.waiting |= 1 << class;
        if !self.arm(now, out) {
            self.wait(now, out);
        }
    }

    /// the queue of `arrival` has no room for it. drops others for it if the queue is by rank,
    /// or cuts it, or the newest packet queued in its place
    #[inline(never)]
    fn make_room(
        &mut self,
        now: Time,
        arrival: &mut Queued,
        limit: &impl Fn(u8, u64) -> u64,
        out: &mut impl Wire,
    ) -> Admission {
        let (class, bytes) = (arrival.packet.class(), arrival.packet.bytes());
        let rank = arrival.packet.rank();
        let queue = &self.queues[usize::from(class)];
        if queue.config.discipline == QueueDiscipline::Pfabric {
            loop {
                let queue = &self.queues[usize::from(class)].packets;
                let ranks = queue.iter().map(|queued| queued.packet.rank()).enumerate();
                match ranks.max_by_key(|(_, rank)| *rank) {
                    Some((last, greatest)) if greatest > rank => {
                        let evicted = self.remove(class, last);
                        self.lose(now, (&evicted.packet, evicted.headers), out);
                    }
                    _ => return Admission::Dropped,
                }
                if self.fits(now, (class, bytes), limit) {
                    return Admission::Accepted;
                }
            }
        }
        let Some(trimming) = queue.config.trimming else {
            return Admission::Dropped;
        };
        if arrival.packet.trim() != Trim::Trimmable {
            return Admission::Dropped;
        }
        let mut admission = Admission::Trimmed;
        let fits_in_place = |newest: &Queued| {
            newest.packet.trim() == Trim::Trimmable && newest.packet.bytes() >= bytes
        };
        if trimming.newest
            && self.tx.random.below(2) == 0
            && let queue = &mut self.queues[usize::from(class)]
            && let Some(newest) = queue.packets.back_mut()
            && fits_in_place(newest)
        {
            let shorter = u64::from(newest.packet.bytes() - bytes);
            queue.bytes -= shorter;
            self.queued -= shorter;
            std::mem::swap(arrival, newest);
            admission = Admission::Accepted;
        }
        let trim = match trimming.last_hop && self.tx.faces_host {
            true => Trim::TrimmedLastHop,
            false => Trim::Trimmed,
        };
        let packet = &mut arrival.packet;
        packet.cut(trimming.bytes, trimming.class, trim);
        let (class, bytes) = (packet.class(), packet.bytes());
        let (dst, src) = (packet.dst(), packet.src());
        if !self.fits(now, (class, bytes), limit) {
            return Admission::Dropped;
        }
        self.tx.counters.trimmed += 1;
        out.lost(now, || Loss::Trimmed { dst, src });
        admission
    }

    /// takes packet number `at` out of the queue of a class
    #[inline(always)]
    fn remove(&mut self, class: u8, at: usize) -> Queued {
        let queue = &mut self.queues[usize::from(class)];
        let queued = match at {
            0 => queue.packets.pop_front(),
            at => queue.packets.remove(at),
        };
        let queued = queued.expect("a packet that was found");
        let bytes = u64::from(queued.packet.bytes());
        queue.bytes -= bytes;
        self.queued -= bytes;
        self.waiting &= !(u32::from(queue.packets.is_empty()) << class);
        queued
    }

    /// on a timer of `Wire::wake`: transmits the next packet. false if the port may not send yet:
    /// an outage has moved that time since the timer was set, or a shaper set the timer
    #[inline(always)]
    pub(super) fn tx_done(&mut self, now: Time, out: &mut impl Wire) -> bool {
        if now < self.tx.free_at {
            if self.queue_length() > 0 {
                self.arm(now, out);
            }
            return false;
        }
        self.armed = false;
        self.serve(now, out);
        true
    }

    /// transmits the next packet of the first class that has one and is not paused, or of
    /// one that takes turns with it
    #[inline(always)]
    fn serve(&mut self, now: Time, out: &mut impl Wire) {
        let ready = self.waiting & !self.held;
        let class = match self.rare {
            None if ready == 0 => return,
            None => ready.trailing_zeros() as u8,
            Some(_) => match self.pick(now) {
                Some(class) => class,
                None => return self.wait(now, out),
            },
        };
        let queue = &mut self.queues[usize::from(class)];
        if queue.config.discipline == QueueDiscipline::Fifo
            && let Some(first) = queue.packets.front()
            && let bytes = u64::from(first.packet.bytes())
            && queue.bytes - bytes < queue.unmarked.1
        {
            // where it is: a copy that is looked at is made field by field
            queue.bytes -= bytes;
            self.queued -= bytes;
            let sent = (&first.packet, first.headers);
            self.tx.transmit(now, sent, self.queued, out);
            queue.packets.pop_front();
            if queue.packets.is_empty() {
                queue.packets.clear();
                self.waiting &= !(1 << class);
            }
        } else {
            self.serve_with_care(now, class, out);
        }
        if self.queued > 0 {
            self.arm(now, out);
        }
    }

    /// where a queue may mark, or is by rank
    fn serve_with_care(&mut self, now: Time, class: u8, out: &mut impl Wire) {
        let queue = &self.queues[usize::from(class)];
        let next = match queue.config.discipline {
            QueueDiscipline::Fifo => 0,
            QueueDiscipline::Pfabric => first_of_least_rank(&queue.packets),
        };
        let mut queued = self.remove(class, next);
        let left = self.queues[usize::from(class)].bytes;
        self.mark(now, MarkAt::Dequeue, left, &mut queued.packet);
        let sent = (&queued.packet, queued.headers);
        self.tx.transmit(now, sent, self.queued, out);
    }

    /// the class that sends next, where strict priority alone may not say
    #[inline(never)]
    fn pick(&mut self, now: Time) -> Option<u8> {
        let ready = self.waiting & !self.held;
        let rare = self.rare.as_mut()?;
        let Some(scheduler) = &mut rare.scheduler else {
            return (ready > 0).then_some(ready.trailing_zeros() as u8);
        };
        let class = scheduler.pick(now, self.held, first(&self.queues))?;
        Some(class as u8)
    }

    /// whether a packet of a class that is held goes at once on an idle port: its shaper lets
    /// it
    #[cold]
    fn passes(&mut self, now: Time, class: usize, bytes: u32) -> bool {
        let empty = self.queues[class].packets.is_empty();
        (self.scheduler()).is_some_and(|scheduler| empty && scheduler.passes(now, class, bytes))
    }

    /// asks for `tx_done` when the first packet that waits for its shaper may go, if there is
    /// one. the port is idle
    #[inline(always)]
    fn wait<W: Wire>(&mut self, now: Time, out: &mut W) {
        if let Some(rare) = &mut self.rare
            && let Some(scheduler) = &mut rare.scheduler
            && let Some(at) = scheduler.wait(now, W::TIMERS, first(&self.queues))
        {
            out.wake((now, at), self.tx.number);
        }
    }

    /// when `tx_done` is next to be called, for a node that sets no timers for it. no class
    /// may be paused meanwhile. `Time::MAX`: nothing is queued, or the link is down for good
    #[inline(always)]
    pub(super) fn due(&self) -> Time {
        match &self.rare {
            _ if self.armed => self.tx.free_at,
            None => Time::MAX,
            Some(rare) => (rare.scheduler.as_ref())
                .and_then(|scheduler| scheduler.next(first(&self.queues)))
                .unwrap_or(Time::MAX),
        }
    }

    /// the far end pauses `class`, or lets it go on. the packet on the wire goes on
    pub(super) fn pause(&mut self, now: Time, class: u8, paused: bool, out: &mut impl Wire) {
        self.hold(class, paused);
        if paused {
            self.tx.counters.pauses += 1;
        } else {
            self.resume(now, out);
        }
    }

    /// keeps `class` from sending, or no longer. `resume` follows
    pub(super) fn hold(&mut self, class: u8, held: bool) {
        let paused = match self.scheduler() {
            Some(scheduler) if scheduler.shapes(class) => &mut scheduler.paused,
            _ => &mut self.held,
        };
        *paused = *paused & !(1 << class) | u32::from(held) << class;
    }

    /// an idle port sends its next packet, if one may leave. whether it was idle
    pub(super) fn resume(&mut self, now: Time, out: &mut impl Wire) -> bool {
        let idle = now >= self.tx.free_at && !self.armed;
        if idle {
            self.serve(now, out);
        } else if self.queue_length() > 0 {
            // no timer is set if the packet on the wire left only paused classes behind
            self.arm(now, out);
        }
        idle
    }

    /// when the first `bytes` of the packet on the wire have left, or now
    pub(super) fn past_head(&self, now: Time, bytes: u32) -> Time {
        let behind = self.tx.on_wire - self.tx.on_wire.min(bytes);
        let rest = self.tx.link.speed.time(behind.into());
        now.max(Time::from_ps(self.tx.until.as_ps() - rest.as_ps()))
    }

    /// a control ordered set of `bytes` takes its time on the wire. whether the packet after
    /// the one on the wire is what waits for it, by `delay_next`
    pub(super) fn takes(&mut self, now: Time, bytes: u32) -> bool {
        let busy = now < self.tx.free_at || self.armed;
        if busy {
            self.delay_next(bytes as i32);
        } else {
            self.tx.free_at = now + self.tx.link.speed.time(bytes.into());
        }
        busy
    }

    /// the next packet begins `bytes` later
    pub(super) fn delay_next(&mut self, bytes: i32) {
        self.tx.link.preamble = self.tx.link.preamble.wrapping_add_signed(bytes);
    }

    fn is_held(&self, class: u8) -> bool {
        self.held >> class & 1 != 0
    }

    /// sends `control` ahead of every packet queued, once the packet on the wire has left.
    /// simplified: gets through a link that is down. in hardware a pause expires and is sent
    /// again, so none that ends meanwhile holds the far end for good
    pub(super) fn control(
        &mut self,
        now: Time,
        control: Control,
        headers: Option<Slot>,
        out: &mut impl Wire,
    ) {
        let frame = Frame::Control(control);
        let Link {
            speed,
            preamble,
            ifg,
            delay,
            ..
        } = self.tx.link;
        let down = self.rare.as_mut().and_then(|rare| rare.down.as_mut());
        let down = down.filter(|down| now < down.until());
        let wire = down.as_ref().map_or(self.tx.free_at, |down| down.wire);
        let sent = wire.max(now) + speed.time(u64::from(preamble + frame.bytes()));
        let wire = sent + speed.time(ifg.into());
        if let Some(down) = down {
            down.wire = wire;
        }
        if wire > self.tx.free_at {
            self.tx.free_at = wire;
            if self.armed {
                // `tx_done` ignores the timer that is set, which now comes too early
                self.wake(now, out);
            }
        }
        out.send(
            (now, sent + delay),
            OutEdge(self.tx.number),
            &frame,
            headers,
        );
    }

    /// asks for `Timer::TxDone` when the port may next send. false if it may now
    pub(super) fn arm(&mut self, now: Time, out: &mut impl Wire) -> bool {
        if !self.armed && self.tx.free_at > now {
            self.armed = true;
            self.wake(now, out);
        }
        self.armed
    }

    /// a link that is down for good says when it comes up again, if it does
    fn wake(&self, now: Time, out: &mut impl Wire) {
        if self.tx.free_at < Time::MAX {
            out.wake((now, self.tx.free_at), self.tx.number);
        }
    }

    /// the packet on the wire goes on. true if the port sends from now, as on
    /// `Timer::TxDone`
    pub(super) fn link_down(&mut self, now: Time, outage: Outage, out: &mut impl Wire) -> bool {
        let wire = self.tx.free_at;
        let rare = self.rare.get_or_insert_default();
        let down = rare.down.get_or_insert(Down {
            wire,
            cut: Time::ZERO,
            disabled: (Time::ZERO, WhileDown::Hold),
        });
        if now >= down.until() {
            down.wire = wire;
        }
        match outage {
            Outage::CableCut { until } => down.cut = down.cut.max(until),
            Outage::Disabled { until, packets } => down.disabled = (until, packets),
        }
        let until = down.wire.max(down.until());
        let was = std::mem::replace(&mut self.tx.free_at, until);
        if down.drops(now) {
            (self.waiting, self.queued) = (0, 0);
            for class in 0..self.queues.len() {
                self.queues[class].bytes = 0;
                for queued in std::mem::take(&mut self.queues[class].packets) {
                    self.lose(now, (&queued.packet, queued.headers), out);
                }
            }
        }
        if !self.armed || self.tx.free_at == was {
            return false;
        }
        if self.tx.free_at > now {
            // the timer set for `was` is still to come. `tx_done` ignores it if it comes first
            self.wake(now, out);
            return false;
        }
        self.tx_done(now, out)
    }

    pub fn is_up(&self, now: Time) -> bool {
        self.down().is_none_or(|down| now >= down.until())
    }

    pub fn speed(&self) -> Speed {
        self.tx.link.speed
    }

    /// whether a host is at the far end
    pub fn faces_host(&self) -> bool {
        self.tx.faces_host
    }

    pub(super) fn classes(&self) -> usize {
        self.queues.len()
    }

    /// a packet of these classes, one bit each, leaves its queue at the head alone and enters
    /// as it came
    pub(super) fn is_fifo(&self, classes: u32) -> bool {
        let among = |class: u8| classes >> class & 1 != 0;
        (0..).zip(&self.queues).all(|(class, queue)| {
            let Queue {
                trimming,
                discipline,
                ..
            } = queue.config;
            let trims = trimming.is_some_and(|to| among(class) || among(to.class));
            !trims && (!among(class) || discipline == QueueDiscipline::Fifo)
        })
    }

    /// class and bytes of the packet sent last
    pub(super) fn last_sent(&self) -> (u8, u32) {
        (self.tx.class, self.tx.on_wire)
    }

    /// bytes of the packet that `class` sends next, if it is a FIFO
    pub(super) fn next_bytes(&self, class: u8) -> Option<u32> {
        let queue = self.queues.get(usize::from(class))?;
        queue.packets.front().map(|queued| queued.packet.bytes())
    }

    /// packets sent and corrupted on the link, unless it sent them again
    pub(super) fn corrupted_for_good(&self) -> u64 {
        match self.tx.link.loss {
            LossModel::LinkLayerRetry { .. } => 0,
            _ => self.tx.counters.corrupted,
        }
    }

    /// bytes queued, the packet on the wire not counted
    pub fn queue_length(&self) -> u64 {
        self.queued
    }

    /// the same of one traffic class
    pub fn class_queue_length(&self, class: u8) -> u64 {
        self.queues
            .get(usize::from(class))
            .map_or(0, |queue| queue.bytes)
    }

    /// packets of one class that are queued
    pub(super) fn packets(&self, class: u8) -> usize {
        self.queues[usize::from(class)].packets.len()
    }

    /// a packet would go on the wire at once
    pub fn is_idle(&self, now: Time) -> bool {
        now >= self.tx.free_at && !self.armed
    }

    /// the far end has paused `class`, or has no credits for it
    pub fn is_paused(&self, class: u8) -> bool {
        let scheduler = self.rare.as_ref().and_then(|rare| rare.scheduler.as_ref());
        let paused = match scheduler {
            Some(scheduler) if scheduler.shapes(class) => scheduler.paused,
            _ => self.held,
        };
        paused >> class & 1 != 0
    }

    pub fn counters(&self) -> PortCounters {
        self.tx.counters
    }

    /// not given the packet: one whose address goes to a call stays in memory, and is
    /// copied there once more on its way
    #[inline(always)]
    fn fits(&self, now: Time, (class, bytes): (u8, u32), limit: &impl Fn(u8, u64) -> u64) -> bool {
        (self.queues.get(usize::from(class))).is_some_and(|queue| {
            let size = queue.config.size.min(limit(class, queue.bytes));
            self.found(now, class) + u64::from(bytes) <= size
        })
    }

    /// bytes of `class` here now: queued, and on the wire until the last bit has left
    #[inline(always)]
    fn found(&self, now: Time, class: u8) -> u64 {
        let on_wire = now < self.tx.until && self.tx.class == class;
        let queue = self.queues.get(usize::from(class));
        let queued = queue.map_or(0, |queue| queue.bytes);
        queued
            + if on_wire {
                u64::from(self.tx.on_wire)
            } else {
                0
            }
    }

    /// marks `packet` if its class marks at this moment and `bytes`, those of its class, or
    /// those of the port are enough
    #[inline(always)]
    fn mark(&mut self, now: Time, at: MarkAt, bytes: u64, packet: &mut Descriptor) {
        let Some(marking) = self.queues[usize::from(packet.class())].config.marking else {
            return;
        };
        let bytes = if marking.at == at {
            bytes
        } else if marking.at == MarkAt::Port && at == MarkAt::Enqueue {
            self.queued
                + if now < self.tx.until {
                    self.tx.on_wire.into()
                } else {
                    0
                }
        } else {
            return;
        };
        let here = marking.last_hop || !self.tx.faces_host;
        if here && packet.ecn() == Ecn::Ect && self.marks(marking, bytes) {
            packet.mark();
            self.tx.counters.marked += 1;
        }
    }

    fn marks(&mut self, marking: Marking, bytes: u64) -> bool {
        let Marking {
            kmin, kmax, pmax, ..
        } = marking;
        // the second number is drawn only below `ALWAYS`: a profile without `pmax` draws
        // what it drew before there was one
        let mut ramp = || {
            self.tx.random.below(kmax - kmin) < bytes - kmin
                && (pmax >= Marking::ALWAYS
                    || self.tx.random.below(Marking::ALWAYS.into()) < u64::from(pmax))
        };
        bytes > kmin && (bytes > kmax || ramp())
    }

    fn lose(
        &mut self,
        now: Time,
        (packet, headers): (&Descriptor, Slot),
        out: &mut impl Wire,
    ) -> Admission {
        self.tx.counters.dropped += 1;
        out.free(headers);
        out.lost(now, || Loss::Dropped {
            dst: packet.dst(),
            src: packet.src(),
            bytes: packet.bytes(),
        });
        Admission::Dropped
    }
}

/// place of the first packet of the flow whose packet has the least rank
fn first_of_least_rank(queue: &VecDeque<Queued>) -> usize {
    let flow = |queued: &Queued| queued.packet.flow();
    let least = queue
        .iter()
        .min_by_key(|queued| queued.packet.rank())
        .map(flow);
    let first = queue.iter().position(|queued| Some(flow(queued)) == least);
    first.unwrap_or(0)
}

#[cfg(test)]
mod tests;
