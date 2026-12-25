//! the sending end of a link: queues by class, one packet on the wire at a time.
//! simplified: every packet costs the same preamble and ifg, though real ports
//! align packets to 8 bytes and let the ifg vary around 12

use super::packet::{Ecn, Packet};
use super::random::Random;
use super::{Event, Record};
use crate::kernel::{Duration, Outbox, Outgoing, Time};
use std::collections::VecDeque;
use std::num::NonZeroU64;

/// time a event takes through `metres` of glass or copper: about 5 ns a metre
pub const fn cable(metres: u64) -> Duration {
    Duration::from_ps(5_000 * metres)
}

/// link speed. kept as the time of one byte, so a serialization delay is whole picoseconds
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Speed(Duration);

impl Speed {
    /// panics unless a byte takes whole picoseconds: `gbps` must divide 8,000
    pub const fn gbps(gbps: u64) -> Speed {
        Speed::mbps(gbps * 1_000)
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
        Duration::from_ps(self.0.as_ps() * bytes)
    }
}

/// speed and framing of a link
#[derive(Clone, Copy, Debug)]
pub struct Link {
    /// time of one byte: 10 ps at 800 Gb/s
    pub speed: Speed,
    /// bytes before each packet. Ethernet: 8
    pub preamble: u32,
    /// idle bytes after each packet. Ethernet: 12 on average
    pub ifg: u32,
    /// cable, plus what the far end takes before the packet can be queued there
    pub delay: Duration,
    /// packets that do not delay the far end
    pub loss: Loss,
}

/// packets a link loses. simplified: by packet, whatever its length, where bit errors
/// lose long packets more often
#[derive(Clone, Copy, PartialEq, Eq, Default, Debug)]
pub enum Loss {
    /// none
    #[default]
    None,
    /// every packet whose count on this link is a multiple of this
    Every(NonZeroU64),
    /// each packet by itself, with this chance in 2^32
    Chance(u32),
}

impl From<Link> for [Link; 2] {
    /// the same link both ways
    fn from(link: Link) -> [Link; 2] {
        [link, link]
    }
}

/// one queue of a port
#[derive(Clone, Copy, Debug)]
pub struct Class {
    /// bytes it holds at most, the packet on the wire counted until its last bit has left
    pub limit: u64,
    /// marks capable packets by the bytes queued
    pub mark: Option<Mark>,
    /// what happens to a trimmable packet when one does not fit
    pub trim: Option<Trim>,
}

/// marking for congestion by the length of a queue
#[derive(Clone, Copy, Debug)]
pub struct Mark {
    /// no packet is marked at this many bytes or fewer
    pub none: u64,
    /// every packet is marked above this many. in between, in proportion
    pub all: u64,
    /// the bytes a packet finds as it arrives, as DCTCP asks. otherwise the bytes
    /// it leaves behind as it goes on the wire, as Ultra Ethernet asks
    pub on_arrival: bool,
}

/// cutting a packet to its headers where it would be dropped
#[derive(Clone, Copy, Debug)]
pub struct Trim {
    /// length left
    pub bytes: u32,
    /// class the cut packet is queued in
    pub class: u8,
    /// half the time, cut the newest packet queued and queue the arrival in its place.
    /// without it the first flows to fill a queue keep it
    pub newest: bool,
}

/// what a port does with the packets it is given while its link is down
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum WhileDown {
    /// queues them
    Hold,
    /// drops them
    Drop,
}

/// what a port did with a packet
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Offer {
    /// on the wire or queued
    Taken,
    /// queued without its payload
    Trimmed,
    /// gone
    Dropped,
}

/// what a port has done so far
#[derive(Clone, Copy, PartialEq, Eq, Default, Debug)]
pub struct Counts {
    /// packets put on the wire
    pub packets: u64,
    /// their bytes
    pub bytes: u64,
    /// packets marked
    pub marked: u64,
    /// packets cut to their headers
    pub trimmed: u64,
    /// packets dropped
    pub dropped: u64,
    /// packets put on the wire that the link lost
    pub lost: u64,
}

/// a class at a port: its rules, the packets that wait, and their bytes
type Waiting<H> = (Class, VecDeque<Packet<H>>, u64);

/// sending end of a link
#[derive(Clone)]
pub struct Port<H> {
    number: u32,
    link: Link,
    /// as many as it was made with. a `Vec` would make every port 8 bytes longer, and
    /// with them a port lies across more lines of the cache
    classes: Box<[Waiting<H>]>,
    /// bytes of a packet the far end waits for before it acts on the packet
    head: u32,
    /// when it may next send: the packet on the wire has left, ifg included, and the
    /// link is up
    free_at: Time,
    /// the packet on the wire: when its last bit leaves, its class, its bytes.
    /// it holds its place in the class until then
    leaving: (Time, u8, u32),
    /// a `Free` timer is pending
    armed: bool,
    /// the link is down until then, and what is offered meanwhile is dropped
    drops: Time,
    random: Random,
    counts: Counts,
}

impl<H> Port<H> {
    /// port `number` of its node, sending on the outgoing edge of that number
    pub fn new(number: u32, link: Link, classes: &[Class], random: Random) -> Port<H> {
        Port {
            number,
            link,
            classes: classes
                .iter()
                .map(|class| (*class, VecDeque::new(), 0))
                .collect(),
            head: u32::MAX,
            free_at: Time::ZERO,
            leaving: (Time::ZERO, 0, 0),
            armed: false,
            drops: Time::ZERO,
            random,
            counts: Counts::default(),
        }
    }

    /// the same port to an end that acts on a packet once `bytes` of it have arrived, as a
    /// switch that cuts through does. the end must send no faster than it receives
    pub fn heard_after(mut self, bytes: u32) -> Port<H> {
        self.head = bytes;
        self
    }

    /// sends `packet` now if the wire is free, else queues it, trims it or drops it
    pub fn offer<W, S, R>(
        &mut self,
        now: Time,
        mut packet: Packet<H>,
        out: &mut Outbox<Event<H, W, S>, Record<R>>,
    ) -> Offer {
        if now >= self.free_at && !self.armed {
            self.put(now, packet, out);
            return Offer::Taken;
        }
        if now < self.drops {
            return self.lose(packet, out);
        }
        let mut offer = Offer::Taken;
        if !self.fits(now, &packet) {
            let class = self.classes.get_mut(usize::from(packet.class));
            let Some((
                Class {
                    trim: Some(trim), ..
                },
                queue,
                held,
            )) = class
            else {
                return self.lose(packet, out);
            };
            if !packet.trimmable || packet.trimmed {
                return self.lose(packet, out);
            }
            let trim = *trim;
            offer = Offer::Trimmed;
            let fits_in_place =
                |newest: &Packet<H>| newest.trimmable && newest.bytes >= packet.bytes;
            if trim.newest && self.random.below(2) == 0 && queue.back().is_some_and(fits_in_place) {
                let newest = queue.back_mut().expect("checked");
                *held -= u64::from(newest.bytes - packet.bytes);
                std::mem::swap(&mut packet, newest);
                offer = Offer::Taken;
            }
            packet.bytes = packet.bytes.min(trim.bytes);
            (packet.class, packet.trimmed) = (trim.class, true);
            if !self.fits(now, &packet) {
                return self.lose(packet, out);
            }
            self.counts.trimmed += 1;
            let (to, from) = (packet.to, packet.from);
            out.record(|| Record::Trimmed { to, from });
        }
        let found = self.found(now, packet.class);
        self.mark(true, found, &mut packet);
        let (_, queue, held) = &mut self.classes[usize::from(packet.class)];
        *held += u64::from(packet.bytes);
        queue.push_back(packet);
        self.arm(now, out);
        offer
    }

    /// on the timer `Free` of this port: the next packet goes on the wire. false if the
    /// port may not send yet: `down` has moved that time since the timer was set
    pub fn free<W, S, R>(
        &mut self,
        now: Time,
        out: &mut Outbox<Event<H, W, S>, Record<R>>,
    ) -> bool {
        if now < self.free_at {
            return false;
        }
        self.armed = false;
        let waiting = (self.classes.iter_mut()).find(|(_, queue, _)| !queue.is_empty());
        if let Some((_, queue, held)) = waiting
            && let Some(mut packet) = queue.pop_front()
        {
            *held -= u64::from(packet.bytes);
            let left = *held;
            self.mark(false, left, &mut packet);
            self.put(now, packet, out);
            if self.backlog() > 0 {
                self.arm(now, out);
            }
        }
        true
    }

    /// asks for the timer `Free` when the port may next send
    pub fn arm<W, S, R>(&mut self, now: Time, out: &mut Outbox<Event<H, W, S>, Record<R>>) {
        if !self.armed && self.free_at > now {
            self.armed = true;
            out.timer(self.free_at - now, Event::TxDone(self.number));
        }
    }

    /// the link is down until `until`, or up if that is not after `now`. the packet on
    /// the wire goes on, and what is queued waits. true if the port sends from now, as
    /// on its timer `Free`
    pub fn down<W, S, R>(
        &mut self,
        now: Time,
        (until, packets): (Time, WhileDown),
        out: &mut Outbox<Event<H, W, S>, Record<R>>,
    ) -> bool {
        let Link { speed, ifg, .. } = self.link;
        let wire = match self.counts.packets {
            0 => Time::ZERO,
            _ => self.leaving.0 + speed.time(ifg.into()),
        };
        let was = std::mem::replace(&mut self.free_at, wire.max(until));
        self.drops = match packets {
            WhileDown::Hold => Time::ZERO,
            WhileDown::Drop => until,
        };
        if !self.armed || self.free_at == was {
            return false;
        }
        if self.free_at > now {
            // the timer set for `was` is still to come. `free` ignores it if it comes first
            out.timer(self.free_at - now, Event::TxDone(self.number));
            return false;
        }
        self.free(now, out)
    }

    /// bytes queued, the packet on the wire not counted
    pub fn backlog(&self) -> u64 {
        self.classes.iter().map(|(.., held)| held).sum()
    }

    /// what it has done so far
    pub fn counts(&self) -> Counts {
        self.counts
    }

    fn put<W, S, R>(
        &mut self,
        now: Time,
        packet: Packet<H>,
        out: &mut Outbox<Event<H, W, S>, Record<R>>,
    ) {
        let Link {
            speed,
            preamble,
            ifg,
            delay,
            loss,
        } = self.link;
        let sent = speed.time((preamble + packet.bytes).into());
        self.free_at = now + sent + speed.time(ifg.into());
        self.leaving = (now + sent, packet.class, packet.bytes);
        self.counts.packets += 1;
        self.counts.bytes += u64::from(packet.bytes);
        // a lost packet takes its time on the wire all the same
        let lost = match loss {
            Loss::None => false,
            Loss::Every(nth) => self.counts.packets.is_multiple_of(nth.get()),
            Loss::Chance(chance) => self.random.below(1 << 32) < u64::from(chance),
        };
        if lost {
            self.counts.lost += 1;
            return out.record(|| Record::Lost {
                to: packet.to,
                from: packet.from,
                bytes: packet.bytes,
            });
        }
        let heard = speed.time((preamble + packet.bytes.min(self.head)).into());
        out.send(Outgoing(self.number), heard + delay, Event::Packet(packet));
    }

    fn fits(&self, now: Time, packet: &Packet<H>) -> bool {
        (self.classes.get(usize::from(packet.class))).is_some_and(|(class, ..)| {
            self.found(now, packet.class) + u64::from(packet.bytes) <= class.limit
        })
    }

    /// bytes of `class` here now: queued, and on the wire until the last bit has left
    fn found(&self, now: Time, class: u8) -> u64 {
        let (until, leaving, bytes) = self.leaving;
        let on_wire = now < until && leaving == class;
        let queued = self
            .classes
            .get(usize::from(class))
            .map_or(0, |class| class.2);
        queued + if on_wire { u64::from(bytes) } else { 0 }
    }

    /// marks `packet` if its class marks at this moment and `bytes` are enough
    fn mark(&mut self, arriving: bool, bytes: u64, packet: &mut Packet<H>) {
        let class = self.classes.get(usize::from(packet.class));
        let Some(Mark { none, all, .. }) = class
            .and_then(|(class, ..)| class.mark)
            .filter(|mark| mark.on_arrival == arriving && packet.ecn == Ecn::Capable)
        else {
            return;
        };
        if bytes > none && (bytes > all || self.random.below(all - none) < bytes - none) {
            packet.ecn = Ecn::Congested;
            self.counts.marked += 1;
        }
    }

    fn lose<W, S, R>(
        &mut self,
        packet: Packet<H>,
        out: &mut Outbox<Event<H, W, S>, Record<R>>,
    ) -> Offer {
        self.counts.dropped += 1;
        out.record(|| Record::Dropped {
            to: packet.to,
            from: packet.from,
            bytes: packet.bytes,
        });
        Offer::Dropped
    }
}
