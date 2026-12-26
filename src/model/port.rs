//! the sending end of a link: one queue per traffic class, strict priority, one packet
//! on the wire at a time. simplified: every packet has the same preamble and IFG, where
//! real ports align packets to 8 bytes and let the IFG vary around 12

use super::packet::{Ecn, Packet, Trimming};
use super::random::Random;
use super::{Fault, Wire};
use crate::kernel::{Duration, Outgoing, Time};
use std::collections::VecDeque;
use std::num::NonZeroU64;

/// propagation delay of `metres` of fiber or copper: 5 ns a metre
pub const fn cable(metres: u64) -> Duration {
    Duration::from_ns(5).times(metres)
}

/// link speed. kept as the time of one byte, so a serialization delay is whole picoseconds
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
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
    pub loss: Loss,
}

/// packets a link loses. simplified: by packet, whatever its length, where bit errors
/// lose long packets more often
#[derive(Clone, Copy, PartialEq, Eq, Default, Debug)]
pub enum Loss {
    #[default]
    None,
    /// every packet whose count on this link is a multiple of this
    Every(NonZeroU64),
    /// each packet by itself, with this chance in 2^32
    Bernoulli(u32),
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
    pub trim: Option<Trim>,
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
pub enum MarkAt {
    /// what the packet finds, as DCTCP
    Enqueue,
    /// what the packet leaves behind, as Ultra Ethernet
    Dequeue,
}

/// packet trimming: a packet that does not fit is cut to its header
#[derive(Clone, Copy, Debug)]
pub struct Trim {
    /// bytes left
    pub bytes: u32,
    /// traffic class of the trimmed packet
    pub class: u8,
    /// half the time, cut the newest packet queued and queue the arrival in its place.
    /// without it the first flows to fill a queue keep it
    pub newest: bool,
    /// a port that faces a host says so in what it trims: `Trimming::TrimmedLastHop`
    pub last_hop: bool,
}

/// what becomes of the packets at a port whose link is down: those queued as it goes down,
/// and those that come meanwhile
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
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
pub struct Counters {
    /// packets put on the wire
    pub packets: u64,
    pub bytes: u64,
    /// packets marked CE
    pub marked: u64,
    pub trimmed: u64,
    pub dropped: u64,
    /// packets put on the wire that the link lost
    pub lost: u64,
}

/// its config, the packets queued, and their bytes
type Waiting<H> = (Queue, VecDeque<Packet<H>>, u64);

#[derive(Clone)]
pub struct Port<H> {
    number: u32,
    link: Link,
    /// as many as it was made with. a `Vec` would make every port 8 bytes longer, and
    /// with them a port lies across more lines of the cache
    queues: Box<[Waiting<H>]>,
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
    /// the link is down until then
    down: Time,
    while_down: WhileDown,
    random: Random,
    counters: Counters,
}

impl<H> Port<H> {
    /// port `number` of its node, sending on the outgoing edge of that number
    pub fn new(number: u32, link: Link, queues: &[Queue], random: Random) -> Port<H> {
        let mut trims = queues.iter().filter_map(|queue| queue.trim);
        assert!(
            trims.all(|trim| usize::from(trim.class) < queues.len()),
            "trimmed packets need a queue of their class"
        );
        Port {
            number,
            link,
            queues: queues
                .iter()
                .map(|class| (*class, VecDeque::new(), 0))
                .collect(),
            head: u32::MAX,
            faces_host: false,
            free_at: Time::ZERO,
            leaving: (Time::ZERO, 0, 0),
            armed: false,
            down: Time::ZERO,
            while_down: WhileDown::Hold,
            random,
            counters: Counters::default(),
        }
    }

    /// whether `ports`, all of one node, have the numbers of their places
    pub(super) fn are_numbered<'a>(mut ports: impl Iterator<Item = &'a Port<H>>) -> bool
    where
        H: 'a,
    {
        (0..)
            .zip(&mut ports)
            .all(|(place, port)| port.number == place)
    }

    /// the same port to an end that acts on a packet once `bytes` of it have arrived, as a
    /// switch that cuts through does. the end must send no faster than it receives
    pub fn cut_through(mut self, bytes: u32) -> Port<H> {
        self.head = bytes;
        self
    }

    /// the same port with a host at the far end
    pub fn facing_host(mut self) -> Port<H> {
        self.faces_host = true;
        self
    }

    /// transmits `packet` now if the port is idle, else queues, trims or drops it
    #[inline(always)]
    pub fn enqueue(
        &mut self,
        now: Time,
        mut packet: Packet<H>,
        out: &mut impl Wire<H>,
    ) -> Admission {
        // checked while the port is idle too: a class it lacks is a mistake in the set-up,
        // and would otherwise show as drops under load
        let class = usize::from(packet.class);
        assert!(
            class < self.queues.len(),
            "a packet of a class the port has no queue for"
        );
        if now >= self.free_at && !self.armed {
            self.transmit(now, packet, out);
            return Admission::Accepted;
        }
        if now < self.down && self.while_down == WhileDown::Drop {
            return self.lose(packet, out);
        }
        let mut offer = Admission::Accepted;
        if !self.fits(now, &packet) {
            let class = self.queues.get_mut(usize::from(packet.class));
            let Some((
                Queue {
                    trim: Some(trim), ..
                },
                queue,
                held,
            )) = class
            else {
                return self.lose(packet, out);
            };
            if packet.trim != Trimming::Trimmable {
                return self.lose(packet, out);
            }
            let trim = *trim;
            offer = Admission::Trimmed;
            let fits_in_place = |newest: &Packet<H>| {
                newest.trim == Trimming::Trimmable && newest.bytes >= packet.bytes
            };
            if trim.newest && self.random.below(2) == 0 && queue.back().is_some_and(fits_in_place) {
                let newest = queue.back_mut().expect("checked");
                *held -= u64::from(newest.bytes - packet.bytes);
                std::mem::swap(&mut packet, newest);
                offer = Admission::Accepted;
            }
            packet.bytes = packet.bytes.min(trim.bytes);
            packet.class = trim.class;
            packet.trim = match trim.last_hop && self.faces_host {
                true => Trimming::TrimmedLastHop,
                false => Trimming::Trimmed,
            };
            if !self.fits(now, &packet) {
                return self.lose(packet, out);
            }
            self.counters.trimmed += 1;
            let (to, from) = (packet.dst, packet.src);
            out.fault(|| Fault::Trimmed { dst: to, src: from });
        }
        let found = self.found(now, packet.class);
        self.mark(MarkAt::Enqueue, found, &mut packet);
        let (_, queue, held) = &mut self.queues[usize::from(packet.class)];
        *held += u64::from(packet.bytes);
        queue.push_back(packet);
        self.arm(now, out);
        offer
    }

    /// on `Timer::TxDone`: transmits the next packet. false if the port may not send yet:
    /// `link_down` has moved that time since the timer was set
    #[inline(always)]
    pub fn tx_done(&mut self, now: Time, out: &mut impl Wire<H>) -> bool {
        if now < self.free_at {
            return false;
        }
        self.armed = false;
        let waiting = (self.queues.iter_mut()).find(|(_, queue, _)| !queue.is_empty());
        if let Some((_, queue, held)) = waiting
            && let Some(mut packet) = queue.pop_front()
        {
            *held -= u64::from(packet.bytes);
            let left = *held;
            self.mark(MarkAt::Dequeue, left, &mut packet);
            self.transmit(now, packet, out);
            if self.queue_length() > 0 {
                self.arm(now, out);
            }
        }
        true
    }

    /// asks for `Timer::TxDone` when the port may next send
    pub fn arm(&mut self, now: Time, out: &mut impl Wire<H>) {
        if !self.armed && self.free_at > now {
            self.armed = true;
            out.tx_done(self.free_at - now, self.number);
        }
    }

    /// the link is down until `until`, or up if that is not after `now`. the packet on
    /// the wire goes on. true if the port sends from now, as on `Timer::TxDone`
    pub fn link_down(
        &mut self,
        now: Time,
        (until, packets): (Time, WhileDown),
        out: &mut impl Wire<H>,
    ) -> bool {
        let Link { speed, ifg, .. } = self.link;
        let wire = match self.counters.packets {
            0 => Time::ZERO,
            _ => self.leaving.0 + speed.time(ifg.into()),
        };
        let was = std::mem::replace(&mut self.free_at, wire.max(until));
        (self.down, self.while_down) = (until, packets);
        if until > now && packets == WhileDown::Drop {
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
            out.tx_done(self.free_at - now, self.number);
            return false;
        }
        self.tx_done(now, out)
    }

    pub fn is_up(&self, now: Time) -> bool {
        now >= self.down
    }

    /// bytes queued, the packet on the wire not counted
    pub fn queue_length(&self) -> u64 {
        self.queues.iter().map(|(.., held)| held).sum()
    }

    pub fn counters(&self) -> Counters {
        self.counters
    }

    #[inline(always)]
    fn transmit(&mut self, now: Time, packet: Packet<H>, out: &mut impl Wire<H>) {
        let Link {
            speed,
            preamble,
            ifg,
            delay,
            loss,
        } = self.link;
        let preamble = u64::from(preamble);
        let sent = speed.time(preamble + u64::from(packet.bytes));
        self.free_at = now + sent + speed.time(ifg.into());
        self.leaving = (now + sent, packet.class, packet.bytes);
        self.counters.packets += 1;
        self.counters.bytes += u64::from(packet.bytes);
        // a lost packet takes its time on the wire all the same
        let lost = match loss {
            Loss::None => false,
            Loss::Every(nth) => self.counters.packets.is_multiple_of(nth.get()),
            Loss::Bernoulli(chance) => self.random.below(1 << 32) < u64::from(chance),
        };
        if lost {
            self.counters.lost += 1;
            return out.fault(|| Fault::Lost {
                dst: packet.dst,
                src: packet.src,
                bytes: packet.bytes,
            });
        }
        let heard = match packet.bytes > self.head {
            true => speed.time(preamble + u64::from(self.head)),
            false => sent,
        };
        out.send(Outgoing(self.number), heard + delay, packet);
    }

    fn fits(&self, now: Time, packet: &Packet<H>) -> bool {
        (self.queues.get(usize::from(packet.class))).is_some_and(|(class, ..)| {
            self.found(now, packet.class) + u64::from(packet.bytes) <= class.size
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

    /// marks `packet` if its class marks at this moment and `bytes` are enough
    #[inline(always)]
    fn mark(&mut self, at: MarkAt, bytes: u64, packet: &mut Packet<H>) {
        let (class, ..) = &self.queues[usize::from(packet.class)];
        let Some(marking) = class.marking else {
            return;
        };
        let here = marking.at == at && (marking.last_hop || !self.faces_host);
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

    fn lose(&mut self, packet: Packet<H>, out: &mut impl Wire<H>) -> Admission {
        self.counters.dropped += 1;
        out.fault(|| Fault::Dropped {
            dst: packet.dst,
            src: packet.src,
            bytes: packet.bytes,
        });
        Admission::Dropped
    }
}
