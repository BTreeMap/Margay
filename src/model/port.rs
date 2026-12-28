//! the sending end of a link: one queue per traffic class, strict priority or deficit round
//! robin between them, one packet on the wire at a time.
//! simplified: every packet has the same preamble and IFG, where real ports align packets to
//! 8 bytes and let the IFG vary around 12

use super::packet::{Ecn, Frame, Packet, Trim};
use super::program::Hop;
use super::random::Random;
use super::scheduler::{Scheduler, Shaper};
use super::{Loss, Wire};
use crate::kernel::{Duration, OutEdge, Time};
use std::collections::VecDeque;
use std::num::NonZeroU64;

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

/// its config, the packets queued, and their bytes
type Waiting<P> = (Queue, VecDeque<Packet<P>>, u64);

#[derive(Clone)]
pub struct Port<P> {
    number: u32,
    link: Link,
    /// as many as it was made with. a `Vec` would make every port 8 bytes longer, and
    /// with them a port lies across more lines of the cache
    queues: Box<[Waiting<P>]>,
    /// where a class takes turns or has a shaper
    scheduler: Option<Box<Scheduler>>,
    /// bytes of a packet the far end waits for before it acts on the packet
    head: u32,
    /// the far end is a host
    faces_host: bool,
    /// when it may next send: the packet on the wire has left, ifg included, and the
    /// link is up
    free_at: Time,
    /// the packet on the wire: when its last bit leaves, its class, its bytes.
    /// it holds its place in the class until then
    leaving: (Time, u8, u32),
    /// a `Timer::TxDone` is pending
    armed: bool,
    /// bit `c`: class `c` may not send, since the far end has paused it. always set for a
    /// class with a shaper, of which `scheduler` knows more
    held: u32,
    /// none if the link was never down. in a box, for a port that is short
    down: Option<Box<Down>>,
    random: Random,
    counters: PortCounters,
}

/// of a port at most: `held` has a bit for each
pub(super) const CLASSES: usize = u32::BITS as usize;

/// the first class that has a packet and is not held
#[inline(always)]
fn ready<P>(queues: &[Waiting<P>], held: u32) -> Option<usize> {
    for (class, (_, queue, _)) in queues.iter().enumerate() {
        if !queue.is_empty() && held >> class & 1 == 0 {
            return Some(class);
        }
    }
    None
}

/// bytes of the first packet of a class
fn first<P>(queues: &[Waiting<P>]) -> impl Fn(usize) -> Option<u32> {
    |class| queues[class].1.front().map(|packet| packet.bytes)
}

impl<P> Port<P> {
    /// port `number` of its node, sending on the outgoing edge of that number
    pub fn new(number: u32, link: Link, queues: &[Queue], random: Random) -> Port<P> {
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
        Port {
            number,
            link,
            queues: queues
                .iter()
                .map(|class| (*class, VecDeque::new(), 0))
                .collect(),
            held: scheduler.as_ref().map_or(0, Scheduler::shaped),
            scheduler: scheduler.map(Box::new),
            head: u32::MAX,
            faces_host: false,
            free_at: Time::ZERO,
            leaving: (Time::ZERO, 0, 0),
            armed: false,
            down: None,
            random,
            counters: PortCounters::default(),
        }
    }

    /// whether `ports`, all of one node, have the numbers of their places
    pub(super) fn are_numbered<'a>(mut ports: impl Iterator<Item = &'a Port<P>>) -> bool
    where
        P: 'a,
    {
        (0..)
            .zip(&mut ports)
            .all(|(place, port)| port.number == place)
    }

    /// the same port to an end that acts on a packet once `bytes` of it have arrived, as a
    /// switch that cuts through does. the end must send no faster than it receives
    pub fn cut_through(mut self, bytes: u32) -> Port<P> {
        self.head = bytes;
        self
    }

    /// the same port with a host at the far end
    pub fn facing_host(mut self) -> Port<P> {
        self.faces_host = true;
        self
    }

    /// transmits `packet` now if the port is idle, else queues, trims or drops it
    #[inline(always)]
    pub fn enqueue(&mut self, now: Time, packet: Packet<P>, out: &mut impl Wire<P>) -> Admission {
        self.admit(now, packet, |_, _| u64::MAX, out)
    }

    /// `enqueue` where queues share a buffer. `limit`: bytes that a queue of this class,
    /// which holds this many, may hold now
    #[inline(always)]
    pub(super) fn admit(
        &mut self,
        now: Time,
        mut packet: Packet<P>,
        limit: impl Fn(u8, u64) -> u64,
        out: &mut impl Wire<P>,
    ) -> Admission {
        // checked while the port is idle too: a class it lacks is a mistake in the set-up,
        // and would otherwise show as drops under load
        let class = usize::from(packet.class);
        assert!(
            class < self.queues.len(),
            "a packet of a class the port has no queue for"
        );
        if now >= self.free_at
            && !self.armed
            && (!self.is_held(packet.class) || self.passes(now, class, packet.bytes))
        {
            self.transmit(now, packet, out);
            return Admission::Accepted;
        }
        if self.down.as_ref().is_some_and(|down| down.drops(now)) {
            return self.lose(packet, out);
        }
        let mut offer = Admission::Accepted;
        while self.queues[class].0.discipline == QueueDiscipline::Pfabric
            && !self.fits(now, (packet.class, packet.bytes), &limit)
        {
            let queue = &self.queues[class].1;
            let ranks = queue.iter().map(|packet| packet.rank).enumerate();
            match ranks.max_by_key(|(_, rank)| *rank) {
                Some((last, rank)) if rank > packet.rank => {
                    let (_, queue, held) = &mut self.queues[class];
                    let out_of_place = queue.remove(last).expect("found");
                    *held -= u64::from(out_of_place.bytes);
                    self.lose(out_of_place, out);
                }
                _ => return self.lose(packet, out),
            }
        }
        if !self.fits(now, (packet.class, packet.bytes), &limit) {
            let class = self.queues.get_mut(usize::from(packet.class));
            let Some((
                Queue {
                    trimming: Some(trimming),
                    ..
                },
                queue,
                held,
            )) = class
            else {
                return self.lose(packet, out);
            };
            if packet.trim != Trim::Trimmable {
                return self.lose(packet, out);
            }
            let trimming = *trimming;
            offer = Admission::Trimmed;
            let fits_in_place =
                |newest: &Packet<P>| newest.trim == Trim::Trimmable && newest.bytes >= packet.bytes;
            if trimming.newest
                && self.random.below(2) == 0
                && queue.back().is_some_and(fits_in_place)
            {
                let newest = queue.back_mut().expect("checked");
                *held -= u64::from(newest.bytes - packet.bytes);
                std::mem::swap(&mut packet, newest);
                offer = Admission::Accepted;
            }
            packet.bytes = packet.bytes.min(trimming.bytes);
            packet.class = trimming.class;
            packet.trim = match trimming.last_hop && self.faces_host {
                true => Trim::TrimmedLastHop,
                false => Trim::Trimmed,
            };
            if !self.fits(now, (packet.class, packet.bytes), &limit) {
                return self.lose(packet, out);
            }
            self.counters.trimmed += 1;
            let (to, from) = (packet.dst, packet.src);
            out.lost(|| Loss::Trimmed { dst: to, src: from });
        }
        let found = self.found(now, packet.class);
        self.mark(now, MarkAt::Enqueue, found, &mut packet);
        let (_, queue, held) = &mut self.queues[usize::from(packet.class)];
        *held += u64::from(packet.bytes);
        queue.push_back(packet);
        if !self.arm(now, out)
            && let Some(delay) = self.wait(now)
        {
            out.tx_done(delay, self.number);
        }
        offer
    }

    /// on `Timer::TxDone`: transmits the next packet. false if the port may not send yet:
    /// an outage has moved that time since the timer was set, or a shaper set the timer
    #[inline(always)]
    pub fn tx_done(&mut self, now: Time, out: &mut impl Wire<P>) -> bool {
        if now < self.free_at {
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
    fn serve(&mut self, now: Time, out: &mut impl Wire<P>) {
        let held = self.held;
        let queues = &mut self.queues;
        let class = match &mut self.scheduler {
            None => ready(queues, held),
            Some(scheduler) => scheduler.pick(now, held, first(queues)),
        };
        let Some(class) = class else {
            if let Some(delay) = self.wait(now) {
                out.tx_done(delay, self.number);
            }
            return;
        };
        let (Queue { discipline, .. }, queue, held) = &mut queues[class];
        if let Some(mut packet) = discipline.next(queue) {
            *held -= u64::from(packet.bytes);
            let left = *held;
            self.mark(now, MarkAt::Dequeue, left, &mut packet);
            self.transmit(now, packet, out);
            if self.queue_length() > 0 {
                self.arm(now, out);
            }
        }
    }

    /// whether a packet of a class that is held goes at once on an idle port: its shaper lets
    /// it
    #[cold]
    fn passes(&mut self, now: Time, class: usize, bytes: u32) -> bool {
        let empty = self.queues[class].1.is_empty();
        (self.scheduler.as_mut())
            .is_some_and(|scheduler| empty && scheduler.passes(now, class, bytes))
    }

    /// until the first packet that waits for its shaper may go, if the port is idle and there
    /// is one that no timer is set for
    #[inline(always)]
    fn wait(&mut self, now: Time) -> Option<Duration> {
        let at = (self.scheduler.as_mut()?).wait(now, first(&self.queues))?;
        Some(at - now)
    }

    /// the far end pauses `class`, or lets it go on. the packet on the wire goes on
    pub fn pause(&mut self, now: Time, class: u8, paused: bool, out: &mut impl Wire<P>) {
        self.hold(class, paused);
        if paused {
            self.counters.pauses += 1;
        } else {
            self.resume(now, out);
        }
    }

    /// keeps `class` from sending, or no longer. `resume` follows
    pub(super) fn hold(&mut self, class: u8, held: bool) {
        let paused = match &mut self.scheduler {
            Some(scheduler) if scheduler.shapes(class) => &mut scheduler.paused,
            _ => &mut self.held,
        };
        *paused = *paused & !(1 << class) | u32::from(held) << class;
    }

    /// an idle port sends its next packet, if one may leave. whether it was idle
    pub(super) fn resume(&mut self, now: Time, out: &mut impl Wire<P>) -> bool {
        let idle = now >= self.free_at && !self.armed;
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
        let (until, _, whole) = self.leaving;
        let rest = self.link.speed.time((whole - whole.min(bytes)).into());
        now.max(Time::from_ps(until.as_ps() - rest.as_ps()))
    }

    /// a control ordered set of `bytes` takes its time on the wire. whether the packet after
    /// the one on the wire is what waits for it, by `delay_next`
    pub(super) fn takes(&mut self, now: Time, bytes: u32) -> bool {
        let busy = now < self.free_at || self.armed;
        if busy {
            self.delay_next(bytes as i32);
        } else {
            self.free_at = now + self.link.speed.time(bytes.into());
        }
        busy
    }

    /// the next packet begins `bytes` later
    pub(super) fn delay_next(&mut self, bytes: i32) {
        self.link.preamble = self.link.preamble.wrapping_add_signed(bytes);
    }

    fn is_held(&self, class: u8) -> bool {
        self.held >> class & 1 != 0
    }

    /// sends `frame` ahead of every packet queued, once the packet on the wire has left.
    /// simplified: gets through a link that is down. in hardware a pause expires and is sent
    /// again, so none that ends meanwhile holds the far end for good
    pub(super) fn control(&mut self, now: Time, frame: Frame<P>, out: &mut impl Wire<P>) {
        let Link {
            speed,
            preamble,
            ifg,
            delay,
            ..
        } = self.link;
        let down = self.down.as_mut().filter(|down| now < down.until());
        let wire = down.as_ref().map_or(self.free_at, |down| down.wire);
        let sent = wire.max(now) + speed.time(u64::from(preamble + frame.bytes()));
        let wire = sent + speed.time(ifg.into());
        if let Some(down) = down {
            down.wire = wire;
        }
        if wire > self.free_at {
            self.free_at = wire;
            if self.armed {
                // `tx_done` ignores the timer that is set, which now comes too early
                self.wake(now, out);
            }
        }
        out.send(OutEdge(self.number), sent - now + delay, frame);
    }

    /// asks for `Timer::TxDone` when the port may next send. false if it may now
    pub fn arm(&mut self, now: Time, out: &mut impl Wire<P>) -> bool {
        if !self.armed && self.free_at > now {
            self.armed = true;
            self.wake(now, out);
        }
        self.armed
    }

    /// a link that is down for good says when it comes up again, if it does
    fn wake(&self, now: Time, out: &mut impl Wire<P>) {
        if self.free_at < Time::MAX {
            out.tx_done(self.free_at - now, self.number);
        }
    }

    /// the packet on the wire goes on. true if the port sends from now, as on
    /// `Timer::TxDone`
    pub fn link_down(&mut self, now: Time, outage: Outage, out: &mut impl Wire<P>) -> bool {
        let wire = self.free_at;
        let down = self.down.get_or_insert_with(|| {
            Box::new(Down {
                wire,
                cut: Time::ZERO,
                disabled: (Time::ZERO, WhileDown::Hold),
            })
        });
        if now >= down.until() {
            down.wire = wire;
        }
        match outage {
            Outage::CableCut { until } => down.cut = down.cut.max(until),
            Outage::Disabled { until, packets } => down.disabled = (until, packets),
        }
        let until = down.wire.max(down.until());
        let was = std::mem::replace(&mut self.free_at, until);
        if down.drops(now) {
            for class in 0..self.queues.len() {
                let (_, queue, held) = &mut self.queues[class];
                *held = 0;
                for packet in std::mem::take(queue) {
                    self.lose(packet, out);
                }
            }
        }
        if !self.armed || self.free_at == was {
            return false;
        }
        if self.free_at > now {
            // the timer set for `was` is still to come. `tx_done` ignores it if it comes first
            self.wake(now, out);
            return false;
        }
        self.tx_done(now, out)
    }

    pub fn is_up(&self, now: Time) -> bool {
        (self.down.as_ref()).is_none_or(|down| now >= down.until())
    }

    pub fn speed(&self) -> Speed {
        self.link.speed
    }

    /// whether a host is at the far end
    pub fn faces_host(&self) -> bool {
        self.faces_host
    }

    pub(super) fn classes(&self) -> usize {
        self.queues.len()
    }

    /// a packet of these classes, one bit each, leaves its queue at the head alone and enters
    /// as it came
    pub(super) fn is_fifo(&self, classes: u32) -> bool {
        let among = |class: u8| classes >> class & 1 != 0;
        (0..).zip(&self.queues).all(|(class, (queue, ..))| {
            let trims = (queue.trimming).is_some_and(|to| among(class) || among(to.class));
            !trims && (!among(class) || queue.discipline == QueueDiscipline::Fifo)
        })
    }

    /// class and bytes of the packet sent last
    pub(super) fn last_sent(&self) -> (u8, u32) {
        (self.leaving.1, self.leaving.2)
    }

    /// bytes of the packet that `class` sends next, if it is a FIFO
    pub(super) fn next_bytes(&self, class: u8) -> Option<u32> {
        let (_, queue, _) = self.queues.get(usize::from(class))?;
        queue.front().map(|packet| packet.bytes)
    }

    /// packets sent and corrupted on the link, unless it sent them again
    pub(super) fn corrupted_for_good(&self) -> u64 {
        match self.link.loss {
            LossModel::LinkLayerRetry { .. } => 0,
            _ => self.counters.corrupted,
        }
    }

    /// bytes queued, the packet on the wire not counted
    pub fn queue_length(&self) -> u64 {
        self.queues.iter().map(|(.., held)| held).sum()
    }

    /// the same of one traffic class
    pub fn class_queue_length(&self, class: u8) -> u64 {
        self.queues
            .get(usize::from(class))
            .map_or(0, |queue| queue.2)
    }

    /// packets of one class that are queued
    pub(super) fn packets(&self, class: u8) -> usize {
        self.queues[usize::from(class)].1.len()
    }

    /// a packet would go on the wire at once
    pub fn is_idle(&self, now: Time) -> bool {
        now >= self.free_at && !self.armed
    }

    /// the far end has paused `class`, or has no credits for it
    pub fn is_paused(&self, class: u8) -> bool {
        let paused = match &self.scheduler {
            Some(scheduler) if scheduler.shapes(class) => scheduler.paused,
            _ => self.held,
        };
        paused >> class & 1 != 0
    }

    pub fn counters(&self) -> PortCounters {
        self.counters
    }

    #[inline(always)]
    fn transmit(&mut self, now: Time, mut packet: Packet<P>, out: &mut impl Wire<P>) {
        let hop = |packet: &Packet<P>| Hop {
            now,
            port: self.number,
            speed: self.link.speed,
            class: packet.class,
            bytes: packet.bytes,
            trimmed: !matches!(packet.trim, Trim::Never | Trim::Trimmable),
            queue_length: self.queue_length(),
            tx_bytes: self.counters.bytes,
        };
        out.departs(hop, &mut packet);
        let Link {
            speed,
            preamble,
            ifg,
            delay,
            loss,
        } = self.link;
        let preamble = u64::from(preamble);
        let sent = speed.time(preamble + u64::from(packet.bytes));
        let mut begins = now;
        if let LossModel::LinkLayerRetry { chance, turnaround } = loss {
            while self.random.below(1 << 32) < u64::from(chance) {
                begins = begins + sent + turnaround;
                self.counters.corrupted += 1;
            }
        }
        self.free_at = begins + sent + speed.time(ifg.into());
        self.leaving = (begins + sent, packet.class, packet.bytes);
        self.counters.packets += 1;
        self.counters.bytes += u64::from(packet.bytes);
        // a corrupted packet takes its time on the wire all the same
        if loss.corrupts(self.counters.packets, &mut self.random) {
            self.counters.corrupted += 1;
            return out.lost(|| Loss::Corrupted {
                dst: packet.dst,
                src: packet.src,
                bytes: packet.bytes,
            });
        }
        let heard = match packet.bytes > self.head {
            true => speed.time(preamble + u64::from(self.head)),
            false => sent,
        };
        let arrives = begins - now + heard + delay;
        out.send(OutEdge(self.number), arrives, Frame::Packet(packet));
    }

    /// not given the packet: one whose address goes to a call stays in memory, and is
    /// copied there once more on its way
    fn fits(&self, now: Time, (class, bytes): (u8, u32), limit: &impl Fn(u8, u64) -> u64) -> bool {
        (self.queues.get(usize::from(class))).is_some_and(|(queue, _, held)| {
            let size = queue.size.min(limit(class, *held));
            self.found(now, class) + u64::from(bytes) <= size
        })
    }

    /// bytes of `class` here now: queued, and on the wire until the last bit has left
    fn found(&self, now: Time, class: u8) -> u64 {
        let (until, leaving, bytes) = self.leaving;
        let on_wire = now < until && leaving == class;
        let queued = self
            .queues
            .get(usize::from(class))
            .map_or(0, |class| class.2);
        queued + if on_wire { u64::from(bytes) } else { 0 }
    }

    /// marks `packet` if its class marks at this moment and `bytes`, those of its class, or
    /// those of the port are enough
    #[inline(always)]
    fn mark(&mut self, now: Time, at: MarkAt, bytes: u64, packet: &mut Packet<P>) {
        let (class, ..) = &self.queues[usize::from(packet.class)];
        let Some(marking) = class.marking else {
            return;
        };
        let bytes = if marking.at == at {
            bytes
        } else if marking.at == MarkAt::Port && at == MarkAt::Enqueue {
            let (until, _, on_wire) = self.leaving;
            self.queue_length() + if now < until { on_wire.into() } else { 0 }
        } else {
            return;
        };
        let here = marking.last_hop || !self.faces_host;
        if here && packet.ecn == Ecn::Ect && self.marks(marking, bytes) {
            packet.ecn = Ecn::Ce;
            self.counters.marked += 1;
        }
    }

    fn marks(&mut self, marking: Marking, bytes: u64) -> bool {
        let Marking {
            kmin, kmax, pmax, ..
        } = marking;
        // the second number is drawn only below `ALWAYS`: a profile without `pmax` draws
        // what it drew before there was one
        let mut ramp = || {
            self.random.below(kmax - kmin) < bytes - kmin
                && (pmax >= Marking::ALWAYS
                    || self.random.below(Marking::ALWAYS.into()) < u64::from(pmax))
        };
        bytes > kmin && (bytes > kmax || ramp())
    }

    fn lose(&mut self, packet: Packet<P>, out: &mut impl Wire<P>) -> Admission {
        self.counters.dropped += 1;
        out.lost(|| Loss::Dropped {
            dst: packet.dst,
            src: packet.src,
            bytes: packet.bytes,
        });
        Admission::Dropped
    }
}

impl QueueDiscipline {
    #[inline(always)]
    fn next<P>(self, queue: &mut VecDeque<Packet<P>>) -> Option<Packet<P>> {
        if self == QueueDiscipline::Fifo {
            return queue.pop_front();
        }
        let flow = |packet: &Packet<P>| (packet.src, packet.dst, packet.entropy);
        let least = flow(queue.iter().min_by_key(|packet| packet.rank)?);
        let first = queue.iter().position(|packet| flow(packet) == least)?;
        queue.remove(first)
    }
}

#[cfg(test)]
mod tests {
    use super::super::packet::Address;
    use super::*;
    use crate::model::{CreditUpdate, Rate};

    /// what a port sent, by the ranks, and the ranks it dropped
    #[derive(Default)]
    struct Log {
        sent: Vec<u32>,
        dropped: u64,
        timers: Vec<Duration>,
    }

    impl Wire<u32> for Log {
        fn send(&mut self, _: OutEdge, _: Duration, frame: Frame<u32>) {
            if let Frame::Packet(packet) = frame {
                self.sent.push(packet.header);
            }
        }

        fn tx_done(&mut self, delay: Duration, _: u32) {
            self.timers.push(delay);
        }

        fn credit_update(&mut self, _: Duration, _: u32, _: CreditUpdate) {
            unreachable!("no credits here");
        }

        fn lost(&mut self, _: impl Fn() -> Loss) {
            self.dropped += 1;
        }
    }

    /// packet `number` of the flow `entropy`
    fn packet(entropy: u32, rank: u32, number: u32) -> Packet<u32> {
        let here = Address { switch: 0, port: 0 };
        Packet {
            dst: here,
            src: here,
            bytes: 1_000,
            entropy,
            rank,
            class: 0,
            ecn: Ecn::NotEct,
            trim: Trim::Never,
            header: number,
        }
    }

    /// 1 ns a byte, no preamble, no gap
    fn port(size: u64) -> Port<u32> {
        let link = Link::new(Speed::gbps(8), Duration::from_ns(1));
        let queue = Queue {
            discipline: QueueDiscipline::Pfabric,
            ..Queue::new(size)
        };
        Port::new(0, link, &[queue], Random::new(0, 0, 0))
    }

    /// flow 1 has 5 packets left and flow 2 has 3: the queue serves flow 2 first. a flow whose
    /// later packet has the least rank sends its earlier one first
    #[test]
    fn a_queue_by_rank_serves_the_flow_of_least_rank_in_order() {
        let (mut port, mut log) = (port(1 << 20), Log::default());
        for (entropy, rank, number) in [(9, 9, 0), (1, 5, 1), (1, 4, 2), (2, 3, 3), (2, 2, 4)] {
            port.enqueue(Time::ZERO, packet(entropy, rank, number), &mut log);
        }
        for step in 1..=5 {
            port.tx_done(Time::ZERO + Duration::from_us(step), &mut log);
        }
        assert_eq!(log.sent, [0, 3, 4, 1, 2]);
    }

    /// two packets fit. a third drops the greater rank, itself if that is its own
    #[test]
    fn a_full_queue_by_rank_drops_the_greatest_rank() {
        let (mut port, mut log) = (port(3_000), Log::default());
        port.enqueue(Time::ZERO, packet(0, 0, 0), &mut log);
        for (rank, number, admission) in [
            (7, 1, Admission::Accepted),
            (5, 2, Admission::Accepted),
            (6, 3, Admission::Accepted),
            (6, 4, Admission::Dropped),
            (1, 5, Admission::Accepted),
        ] {
            let packet = packet(number, rank, number);
            assert_eq!(port.enqueue(Time::ZERO, packet, &mut log), admission);
        }
        for step in 1..=3 {
            port.tx_done(Time::ZERO + Duration::from_us(step), &mut log);
        }
        assert_eq!((log.sent, log.dropped), (vec![0, 5, 2], 3));
    }

    /// a control frame goes ahead of what is queued and moves it back by its own length. a
    /// paused class waits, and the other goes on
    #[test]
    fn a_control_frame_overtakes_and_a_paused_class_waits() {
        let (mut port, mut log) = (port(1 << 20), Log::default());
        let us = |us| Time::ZERO + Duration::from_us(us);
        port.enqueue(us(0), packet(0, 0, 0), &mut log);
        port.enqueue(us(0), packet(0, 0, 1), &mut log);
        let pause = Frame::Pause {
            class: 0,
            paused: true,
        };
        port.control(us(0), pause, &mut log);
        assert_eq!(log.timers, [Duration::from_us(1), Duration::from_ns(1_064)]);
        assert!(!port.tx_done(us(1), &mut log));
        port.pause(us(1), 0, true, &mut log);
        assert!(port.tx_done(us(1) + Duration::from_ns(64), &mut log));
        assert_eq!(log.sent, [0]);
        port.enqueue(us(2), packet(0, 0, 2), &mut log);
        assert_eq!((log.sent.len(), port.queue_length()), (1, 2_000));
        port.pause(us(3), 0, false, &mut log);
        assert!(port.tx_done(us(4), &mut log));
        assert_eq!(log.sent, [0, 1, 2]);
        assert_eq!(port.counters().pauses, 1);
    }

    /// a pause ends while a packet of another class is on the wire: what waited goes next, and
    /// not whatever comes in once the port is free
    #[test]
    fn a_class_goes_on_after_the_packet_of_another() {
        let link = Link::new(Speed::gbps(8), Duration::from_ns(1));
        let mut port = Port::new(0, link, &[Queue::new(1 << 20); 2], Random::new(0, 0, 0));
        let mut log = Log::default();
        let ns = |ns| Time::ZERO + Duration::from_ns(ns);
        let data = Packet {
            class: 1,
            ..packet(0, 0, 0)
        };
        port.pause(ns(0), 1, true, &mut log);
        port.enqueue(ns(0), data, &mut log);
        port.enqueue(ns(0), packet(0, 0, 1), &mut log);
        assert_eq!((log.sent.len(), log.timers.len()), (1, 0));
        port.pause(ns(400), 1, false, &mut log);
        assert_eq!(log.timers, [Duration::from_ns(600)]);
        assert!(port.tx_done(ns(1_000), &mut log));
        assert_eq!(log.sent, [1, 0]);
    }

    /// class 0 behind a bucket, class 1 without, and pauses of both. against a port and a bucket
    /// kept here, nanosecond by nanosecond
    #[test]
    fn a_shaper_holds_a_class_back_and_nothing_else() {
        let mut dice = Random::new(1, 0, 0);
        let ns = |ns| Time::ZERO + Duration::from_ns(ns);
        for burst in [92, 168, 1_000] {
            let link = Link::new(Speed::gbps(8), Duration::from_ns(1));
            // a byte takes 1 ns on the link and 20 ns in the bucket
            let shaped = Queue {
                shaper: Some(Shaper {
                    rate: Rate::mbps(400),
                    burst,
                }),
                ..Queue::new(1 << 20)
            };
            let queues = [shaped, Queue::new(1 << 20)];
            let mut port = Port::new(0, link, &queues, Random::new(0, 0, 0));
            let mut log = Log::default();
            let mut timers: Vec<u64> = Vec::new();
            // what has come and not left, by class: bytes. and tokens, in twentieths
            let mut waiting = [VecDeque::new(), VecDeque::new()];
            let (mut tokens, mut free_at) = (20 * u64::from(burst), 0);
            let mut paused = [false; 2];
            for now in 0..200_000 {
                let mut due = timers.iter().filter(|timer| **timer == now).count();
                timers.retain(|timer| *timer > now);
                let comes = dice.below(if now % 50_000 < 25_000 { 900 } else { 2_500 }) == 0;
                if comes {
                    let class = dice.below(2) as u8;
                    let bytes = if class == 0 {
                        76 + dice.below(17) as u32
                    } else {
                        1_000
                    };
                    waiting[usize::from(class)].push_back(bytes);
                    let packet = Packet {
                        class,
                        bytes,
                        ..packet(0, 0, u32::from(class) << 16 | bytes)
                    };
                    port.enqueue(ns(now), packet, &mut log);
                }
                if dice.below(10_000) == 0 {
                    let class = dice.below(2) as usize;
                    paused[class] = !paused[class];
                    port.pause(ns(now), class as u8, paused[class], &mut log);
                }
                while due > 0 {
                    due -= 1;
                    port.tx_done(ns(now), &mut log);
                }
                timers.extend(
                    log.timers
                        .drain(..)
                        .map(|delay| now + delay.as_ps() / 1_000),
                );
                tokens = (tokens + 1).min(20 * u64::from(burst));
                let may = |class: usize| {
                    let bytes = waiting[class].front().copied().filter(|_| !paused[class])?;
                    (class == 1 || 20 * u64::from(bytes) <= tokens).then_some(bytes)
                };
                let next = (0..2).find_map(|class| Some((class, may(class)?)));
                let next = next.filter(|_| now >= free_at);
                let sent = log.sent.pop();
                assert!(log.sent.is_empty());
                assert_eq!(
                    sent,
                    next.map(|(class, bytes)| (class as u32) << 16 | bytes)
                );
                if let Some((class, bytes)) = next {
                    waiting[class].pop_front();
                    free_at = now + u64::from(bytes);
                    tokens -= if class == 0 { 20 * u64::from(bytes) } else { 0 };
                }
            }
            assert!(port.counters().packets > 100);
        }
    }
}
