//! all that a port does in a visit, in one loop: when each packet leaves, and what it finds. a
//! packet stays where it came in, and goes to a queue only if it is still here when the visit
//! ends

use super::short::is_short;
use super::{Link, LossModel, MarkAt, Port, Queue, QueueDiscipline, Queued, Transmitter};
use crate::kernel::{Group, OutEdge, Place, Slot, Time};
use crate::model::Wire;
use crate::model::packet::{Descriptor, Frame};
use crate::model::program::Hop;

/// how long a packet takes to the far end of a link. times are in ps
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) struct Serialization {
    eight_bytes: u64,
    /// in bytes
    preamble: u64,
    ifg: u64,
    /// the far end hears of a packet after its head, or after all of it. `head` has the ifg in
    /// it, which `delay` has not
    head: u64,
    delay: u64,
}

impl Serialization {
    pub(super) fn new(link: &Link, head: u32) -> Serialization {
        let time = |bytes: u64| link.speed.time(bytes).as_ps();
        let (preamble, ifg) = (u64::from(link.preamble), time(link.ifg.into()));
        Serialization {
            eight_bytes: time(8),
            preamble,
            ifg,
            head: time(preamble + u64::from(head)) + ifg,
            delay: link.delay.as_ps().wrapping_sub(ifg),
        }
    }

    #[inline(always)]
    pub(super) fn time(&self, bytes: u64) -> u64 {
        bytes * self.eight_bytes / 8
    }

    /// `short::is_short`
    #[inline(always)]
    pub(super) fn is_short(&self, wait: u64, most: u32, count: usize, limit: u64) -> bool {
        is_short(self.eight_bytes, wait, most.into(), count as u64, limit)
    }

    /// until the next packet may begin
    #[inline(always)]
    pub(super) fn takes(&self, bytes: u32) -> u64 {
        self.time(self.preamble + u64::from(bytes)) + self.ifg
    }

    /// a packet begins at `now`. when the far end hears of it, and when the next may begin
    #[inline(always)]
    pub(super) fn send(&self, now: u64, bytes: u32) -> (u64, u64) {
        let takes = self.takes(bytes);
        let arrival = (now + takes.min(self.head)).wrapping_add(self.delay);
        (arrival, now + takes)
    }

    /// `Transmitter::free_at` and `Transmitter::until`
    #[inline(always)]
    pub(super) fn ends(&self, free_at: u64) -> (Time, Time) {
        (Time::from_ps(free_at), Time::from_ps(free_at - self.ifg))
    }
}

/// a port of these serves each class in one order, and needs no random number to send
pub(super) fn is_plain(queues: &[Queue], loss: LossModel) -> bool {
    let is_fifo = |queue: &Queue| queue.discipline == QueueDiscipline::Fifo;
    loss == LossModel::None && queues.iter().all(is_fifo)
}

/// memory for the visit of a port
#[derive(Clone, Default)]
pub(in crate::model) struct Room {
    lines: Vec<Line>,
    /// by the place of a packet that waits where it came in, that of the next of its class
    links: Vec<Place>,
}

/// the packets of a class that wait
#[derive(Clone, Copy, Default)]
struct Line {
    bytes: u64,
    /// so many are in the queue of the class. they go first
    queued: u32,
    /// and so many where they came in, the first and the last at these places
    others: u32,
    first: Place,
    last: Place,
}

/// what `Inbox::divide` is to note of a packet: its bytes, and above these its class
#[inline(always)]
pub(in crate::model) fn note(packet: &Descriptor) -> u32 {
    packet.bytes() | u32::from(packet.class()) << 16
}

/// and of what is no packet: a class that no port has
pub(in crate::model) const NO_PACKET: u32 = u32::MAX;

/// of what is noted as a packet
#[inline(always)]
fn packet_mut<'a>(arrivals: &'a mut Group<Frame>, place: Place) -> (&'a mut Descriptor, Slot) {
    match arrivals.message(place) {
        (Frame::Packet(packet), Some(headers)) => (packet, headers),
        _ => unreachable!("noted as a packet"),
    }
}

#[inline(always)]
pub(super) fn packet_at(arrivals: &mut Group<Frame>, place: Place) -> (Descriptor, Slot) {
    let (packet, headers) = packet_mut(arrivals, place);
    (*packet, headers)
}

/// the numbers of the bits that are set
fn ones(mut bits: u32) -> impl Iterator<Item = usize> {
    std::iter::from_fn(move || {
        let bit = bits.trailing_zeros();
        bits &= bits.wrapping_sub(1);
        (bit < u32::BITS).then_some(bit as usize)
    })
}

impl Port {
    /// `calm` and `sweep` are for such a port alone
    #[inline(always)]
    pub(in crate::model) fn is_plain(&self) -> bool {
        self.tx.profile.is_plain && !self.tx.is_rare
    }

    /// does what `admit` and `tx_done` do, for `arrivals` from number `next` on and up to `until`.
    /// returns the number of the first that has to go to `admit` instead, with all done that is
    /// due by its time: it is no packet, or one without room. or how many there are
    #[inline(always)]
    pub(in crate::model) fn sweep<W: Wire>(
        &mut self,
        arrivals: &mut Group<Frame>,
        mut next: usize,
        until: Time,
        Room { lines, links }: &mut Room,
        out: &mut W,
    ) -> usize {
        if !self.is_plain() {
            return next;
        }
        let Transmitter {
            free_at: port_free_at,
            until: port_left_at,
            on_wire,
            class: port_class,
            armed,
            number,
            packets,
            bytes: port_bytes,
            profile,
            random,
            marked,
            ..
        } = &mut self.tx;
        let (held, before) = (self.held, self.waiting);
        lines.clear();
        lines.resize(profile.classes.len(), Line::default());
        // a queue that is empty is not looked at, for it may be out of the cache
        for class in ones(before) {
            let queue = &self.queues[class];
            (lines[class].bytes, lines[class].queued) = (queue.bytes, queue.packets.len() as u32);
        }
        if links.len() < arrivals.end() {
            links.resize(arrivals.end(), Place::default());
        }
        let (wire, after) = (profile.wire, until.as_ps().saturating_add(1));
        let (mut free_at, mut left_at) = (port_free_at.as_ps(), port_left_at.as_ps());
        // of the last packet that left
        let mut noted_last = u32::from(*on_wire) | u32::from(*port_class) << 16;
        let (mut waiting, mut queued) = (before, self.queued);
        let (mut left, mut sent) = (0, 0);
        loop {
            let arrival = arrivals.get(next);
            let time = arrival.map_or(u64::MAX, |(time, _)| time.as_ps());
            let ready = waiting & !held;
            let (now, noted);
            let (mut packet, headers): (Descriptor, Slot);
            if ready != 0 && free_at < time.min(after) {
                let class = ready.trailing_zeros() as usize;
                let line = &mut lines[class];
                now = free_at;
                if line.queued > 0 {
                    let first = (self.queues[class].packets).pop_front();
                    let first = first.expect("as many as there were");
                    (packet, headers) = (first.packet, first.headers);
                    noted = note(&packet);
                    line.queued -= 1;
                } else {
                    let place = line.first;
                    (packet, headers) = packet_at(arrivals, place);
                    noted = arrivals.note(place);
                    line.others -= 1;
                    if line.others > 0 {
                        line.first = links[place.index()];
                    }
                }
                let bytes = u64::from(noted & 0xffff);
                line.bytes -= bytes;
                queued -= bytes;
                waiting ^= u32::from(line.queued + line.others == 0) << class;
                let limits = &profile.classes[class];
                if line.bytes >= limits.unmarked.1
                    && let Some(marking) = &limits.config.marking
                {
                    *marked += u64::from(marking.mark(line.bytes, &mut packet, profile, random));
                }
                out.leaves(Time::from_ps(now), class as u8, (queued + bytes, queued));
            } else {
                let Some((_, place)) = arrival else {
                    break;
                };
                (now, noted) = (time, arrivals.note(place));
                let class = (noted >> 16) as usize;
                let Some(limits) = profile.classes.get(class) else {
                    break;
                };
                if ready != 0 || free_at > now || held >> class & 1 != 0 {
                    let (line, bytes) = (&mut lines[class], u64::from(noted & 0xffff));
                    let on_wire = match now <= left_at {
                        true => noted_last,
                        false => 0,
                    };
                    let same = match on_wire >> 16 == noted >> 16 {
                        true => u64::from(on_wire & 0xffff),
                        false => 0,
                    };
                    let found = line.bytes + same;
                    if found + bytes > limits.config.size {
                        break;
                    }
                    if found >= limits.unmarked.0
                        && let Some(marking) = &limits.config.marking
                    {
                        let found = match marking.at {
                            MarkAt::Port => queued + u64::from(on_wire & 0xffff),
                            _ => found,
                        };
                        let packet = packet_mut(arrivals, place).0;
                        *marked += u64::from(marking.mark(found, packet, profile, random));
                    }
                    match line.others {
                        0 => line.first = place,
                        _ => links[line.last.index()] = place,
                    }
                    line.last = place;
                    line.others += 1;
                    line.bytes += bytes;
                    queued += bytes;
                    waiting |= 1 << class;
                    if W::SHARES {
                        let when = (Time::from_ps(now), arrivals.rank(next));
                        let came = (arrivals.from(place), class as u8);
                        out.waits(when, came, (queued - bytes, queued));
                    }
                    next += 1;
                    continue;
                }
                (packet, headers) = packet_at(arrivals, place);
                next += 1;
            }
            // `Transmitter::transmit`
            if W::EGRESS {
                let hop = |packet: &Descriptor| Hop {
                    now: Time::from_ps(now),
                    port: (*number).into(),
                    speed: profile.link.speed,
                    class: packet.class(),
                    bytes: packet.bytes(),
                    trimmed: packet.trim().trimmed(),
                    queue_length: queued,
                    tx_bytes: *port_bytes + sent,
                };
                out.egress(hop, &packet, headers);
            }
            let arrival;
            (arrival, free_at) = wire.send(now, noted & 0xffff);
            left_at = free_at - wire.ifg;
            let times = (Time::from_ps(now), Time::from_ps(arrival));
            let edge = OutEdge((*number).into());
            out.send(times, edge, &Frame::Packet(packet), Some(headers));
            noted_last = noted;
            sent += u64::from(noted & 0xffff);
            left += 1;
        }
        (*port_free_at, *port_left_at) = (Time::from_ps(free_at), Time::from_ps(left_at));
        (*on_wire, *port_class) = (noted_last as u16, (noted_last >> 16) as u8);
        *packets += left;
        *port_bytes += sent;
        *armed = waiting & !held != 0;
        (self.waiting, self.queued) = (waiting, queued);
        for class in ones(before | waiting) {
            let (line, queue) = (&lines[class], &mut self.queues[class]);
            queue.bytes = line.bytes;
            if queue.packets.is_empty() {
                queue.packets.clear();
            }
            let mut place = line.first;
            for left in (0..line.others).rev() {
                let (packet, headers) = packet_at(arrivals, place);
                queue.packets.push_back(Queued { packet, headers });
                if left > 0 {
                    place = links[place.index()];
                }
            }
        }
        next
    }
}
