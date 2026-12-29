//! all that a port does in a visit of its own, in one loop: when each packet leaves, and what
//! it finds. a packet stays where it came in, and goes to a queue only if it is still here when
//! the visit ends

use super::{Limits, Link, LossModel, MarkAt, Port, Queue, QueueDiscipline, Queued, Transmitter};
use crate::kernel::{Group, Onward, Place, Slot, Time};
use crate::model::Wire;
use crate::model::packet::{Descriptor, Frame};
use crate::model::program::Hop;

/// what a packet takes on a wire. times are in ps
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) struct Rate {
    eight_bytes: u64,
    /// in bytes
    preamble: u64,
    ifg: u64,
    /// the far end hears of a packet after its head, or after all of it. `head` has the ifg in
    /// it, which `delay` has not
    head: u64,
    delay: u64,
}

impl Rate {
    pub(super) fn new(link: &Link, head: u32) -> Rate {
        let time = |bytes: u64| link.speed.time(bytes).as_ps();
        let (preamble, ifg) = (u64::from(link.preamble), time(link.ifg.into()));
        Rate {
            eight_bytes: time(8),
            preamble,
            ifg,
            head: time(preamble + u64::from(head)) + ifg,
            delay: link.delay.as_ps().wrapping_sub(ifg),
        }
    }

    #[inline(always)]
    fn time(&self, bytes: u64) -> u64 {
        bytes * self.eight_bytes / 8
    }

    /// until the next packet may begin
    #[inline(always)]
    fn takes(&self, bytes: u32) -> u64 {
        self.time(self.preamble + u64::from(bytes)) + self.ifg
    }

    /// a packet begins at `now`. when the next may
    #[inline(always)]
    fn send(&self, now: u64, bytes: u32, place: Place) -> (Onward, u64) {
        let takes = self.takes(bytes);
        let onward = Onward {
            now: Time::from_ps(now),
            arrival: Time::from_ps((now + takes.min(self.head)).wrapping_add(self.delay)),
            place,
        };
        (onward, now + takes)
    }
}

/// memory for the visit of a port
#[derive(Clone, Default)]
pub(in crate::model) struct Room {
    /// what leaves
    pub(in crate::model) onward: Vec<Onward>,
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

/// what is noted of a packet at `place`
#[inline(always)]
fn packet<'a>(arrivals: &'a mut Group<Frame>, place: Place) -> (&'a mut Descriptor, Slot) {
    match arrivals.message(place) {
        (Frame::Packet(packet), Some(headers)) => (packet, headers),
        _ => unreachable!("noted as a packet"),
    }
}

fn bits(mut bits: u32) -> impl Iterator<Item = usize> {
    std::iter::from_fn(move || {
        let bit = bits.trailing_zeros();
        bits &= bits.wrapping_sub(1);
        (bit < u32::BITS).then_some(bit as usize)
    })
}

impl Port {
    /// does what `admit` and `tx_done` do, for `arrivals` from number `next` on and up to `until`.
    /// what leaves is in `room.onward`, and has to be sent. returns the number of the first that
    /// has to go to `admit` instead, with all done that is due by its time: it is no packet, or
    /// one without room. or how many there are
    #[inline(always)]
    pub(in crate::model) fn sweep<W: Wire>(
        &mut self,
        arrivals: &mut Group<Frame>,
        mut next: usize,
        until: Time,
        room: &mut Room,
        out: &mut W,
    ) -> usize {
        room.onward.clear();
        if self.tx.is_rare || !self.tx.profile.is_plain {
            return next;
        }
        if next == 0 && !W::SHARES && !W::DEPARTS && self.calm(arrivals, until, &mut room.onward) {
            return arrivals.len();
        }
        let Room {
            onward,
            lines,
            links,
        } = room;
        onward.clear();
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
        for class in bits(before) {
            let queue = &self.queues[class];
            (lines[class].bytes, lines[class].queued) = (queue.bytes, queue.packets.len() as u32);
        }
        if links.len() < arrivals.end() {
            links.resize(arrivals.end(), Place::default());
        }
        let (rate, until) = (profile.rate, until.as_ps());
        let mut free_at = port_free_at.as_ps();
        let mut wire = u32::from(*on_wire) | u32::from(*port_class) << 16;
        let (mut waiting, mut queued, mut sent) = (before, self.queued, 0);
        loop {
            let arrival = arrivals.get(next);
            let time = arrival.map_or(u64::MAX, |(time, _)| time.as_ps());
            let ready = waiting & !held;
            let (now, place, noted);
            if ready != 0 && free_at <= time.min(until) {
                // a port that is due as a packet comes in is served first
                let class = ready.trailing_zeros() as usize;
                let line = &mut lines[class];
                now = free_at;
                if line.queued > 0 {
                    let queue = &mut self.queues[class].packets;
                    let first = queue.pop_front().expect("as many as there were");
                    noted = note(&first.packet);
                    place = arrivals.add(&Frame::Packet(first.packet), Some(first.headers));
                    line.queued -= 1;
                } else {
                    place = line.first;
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
                    let (packet, _) = packet(arrivals, place);
                    *marked += u64::from(marking.mark(line.bytes, packet, profile, random));
                }
                out.leaves(Time::from_ps(now), class as u8, (queued + bytes, queued));
            } else {
                let Some((_, at)) = arrival else {
                    break;
                };
                (now, place, noted) = (time, at, arrivals.note(at));
                let class = (noted >> 16) as usize;
                let Some(limits) = profile.classes.get(class) else {
                    break;
                };
                if ready != 0 || free_at > now || held >> class & 1 != 0 {
                    let (line, bytes) = (&mut lines[class], u64::from(noted & 0xffff));
                    let on_wire = match now + rate.ifg < free_at {
                        true => wire,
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
                        let (packet, _) = packet(arrivals, place);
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
                        let when = (Time::from_ps(now), arrivals.from(place));
                        out.waits(when, class as u8, (queued - bytes, queued));
                    }
                    next += 1;
                    continue;
                }
                next += 1;
            }
            // `Transmitter::transmit`
            if W::DEPARTS {
                let (packet, headers) = packet(arrivals, place);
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
                out.departs(hop, packet, headers);
            }
            let (packet, free) = rate.send(now, noted & 0xffff, place);
            onward.push(packet);
            (free_at, wire) = (free, noted);
            sent += u64::from(noted & 0xffff);
        }
        if !onward.is_empty() {
            *port_free_at = Time::from_ps(free_at);
            *port_left_at = Time::from_ps(free_at - rate.ifg);
        }
        (*on_wire, *port_class) = (wire as u16, (wire >> 16) as u8);
        *packets += onward.len() as u64;
        *port_bytes += sent;
        *armed = waiting & !held != 0;
        (self.waiting, self.queued) = (waiting, queued);
        for class in bits(before | waiting) {
            let (line, queue) = (&lines[class], &mut self.queues[class]);
            queue.bytes = line.bytes;
            if queue.packets.is_empty() {
                queue.packets.clear();
            }
            let mut place = line.first;
            for left in (0..line.others).rev() {
                let (packet, headers) = packet(arrivals, place);
                let packet = *packet;
                queue.packets.push_back(Queued { packet, headers });
                if left > 0 {
                    place = links[place.index()];
                }
            }
        }
        next
    }
}

/// packets of one class that leave in the order they came
#[derive(Clone, Copy)]
struct Turns {
    rate: Rate,
    free_at: u64,
    /// the longest that one waits
    wait: u64,
}

impl Turns {
    /// `packets`: when each came, where it is, and what is noted of it
    // a function for itself: the loop needs all registers
    #[inline(never)]
    fn plan(
        mut self,
        packets: impl Iterator<Item = (Time, Place, u32)>,
        onward: &mut Vec<Onward>,
    ) -> Turns {
        onward.extend(packets.map(|(came, place, note)| {
            let now = self.free_at.max(came.as_ps());
            self.wait = self.wait.max(now - came.as_ps());
            self.send(now, note & 0xffff, place)
        }));
        self
    }

    #[inline(always)]
    fn send(&mut self, now: u64, bytes: u32, place: Place) -> Onward {
        let packet;
        (packet, self.free_at) = self.rate.send(now, bytes, place);
        packet
    }
}

impl Port {
    /// all of `sweep` where packets of one class come to a short queue. they leave in the order
    /// they came, so when each does takes no look at the queue.
    ///
    /// nor does what it finds: all that one finds in the queue is gone by the time it leaves, so
    /// that is no more than fits into its wait. all that one leaves behind, but for the last, is
    /// gone by the time that the last leaves, which was there already, so that fits into the wait
    /// of the last. beside these there is one packet on the wire. so if none waits for longer than
    /// the least limit less 2 packets takes, then none is marked, cut or dropped. else this does
    /// nothing, and returns false
    #[inline(always)]
    fn calm(&mut self, arrivals: &mut Group<Frame>, until: Time, onward: &mut Vec<Onward>) -> bool {
        let Some((_, first)) = arrivals.get(0) else {
            return false;
        };
        let first = arrivals.note(first);
        // bits that differ between them, all bytes, and when the last came
        let (mut other, mut came, mut last) = (0, 0, Time::ZERO);
        for (time, place) in arrivals.places() {
            let note = arrivals.note(place);
            other |= note ^ first;
            came += u64::from(note & 0xffff);
            last = time;
        }
        let class = (first >> 16) as usize;
        let Port {
            waiting,
            held,
            queued: bytes,
            tx,
            queues,
            ..
        } = self;
        let (rate, classes) = (tx.profile.rate, &tx.profile.classes);
        let Some(Limits { calm, .. }) = classes.get(class) else {
            return false;
        };
        let mut turns = Turns {
            rate,
            free_at: tx.free_at.as_ps(),
            wait: rate.time(*bytes),
        };
        let is_one = other >> 16 == 0 && *waiting & !(1 << class) == 0;
        // the last waits for about as long as this, if the wire is never free before
        let ahead = turns.free_at + rate.time(*bytes + came);
        if *held != 0 || !is_one || turns.wait.max(ahead.saturating_sub(last.as_ps())) > *calm {
            return false;
        }
        let mut most = (first | other) & 0xffff | u32::from(tx.on_wire);
        if *waiting != 0 {
            for (place, queued) in (arrivals.end()..).zip(&queues[class].packets) {
                let (place, bytes) = (Place::from_index(place), queued.packet.bytes());
                onward.push(turns.send(turns.free_at, bytes, place));
                most |= bytes;
            }
        }
        let (kept, before) = (onward.len(), *bytes);
        let packets = arrivals.places();
        let packets = packets.map(|(time, place)| (time, place, arrivals.note(place)));
        turns = turns.plan(packets, onward);
        // each time is rounded down, by less than 1 ps
        let rounded = onward.len() as u64 + 1;
        if turns.wait + rate.time(2 * u64::from(most)) + rounded > *calm {
            onward.clear();
            return false;
        }
        // what cannot begin by the end stays
        while onward.last().is_some_and(|last| last.now > until) {
            onward.pop();
        }
        let drained = onward.len().min(kept);
        let passed = onward.len() - drained;
        if let Some(last) = onward.last() {
            let bytes = match passed {
                0 => queues[class].packets[drained - 1].packet.bytes(),
                _ => arrivals.note(last.place) & 0xffff,
            };
            let free_at = last.now.as_ps() + rate.takes(bytes);
            tx.free_at = Time::from_ps(free_at);
            tx.until = Time::from_ps(free_at - rate.ifg);
            (tx.on_wire, tx.class) = (bytes as u16, class as u8);
            tx.packets += onward.len() as u64;
        }
        if drained > 0 || passed < arrivals.len() {
            let queue = &mut queues[class];
            for Queued { packet, headers } in queue.packets.drain(..drained) {
                *bytes -= u64::from(packet.bytes());
                arrivals.add(&Frame::Packet(packet), Some(headers));
            }
            for nth in passed..arrivals.len() {
                let (_, place) = arrivals.get(nth).expect("one of them");
                let (packet, headers) = packet(arrivals, place);
                *bytes += u64::from(packet.bytes());
                let packet = *packet;
                queue.packets.push_back(Queued { packet, headers });
            }
            queue.bytes = *bytes;
            *waiting = u32::from(!queue.packets.is_empty()) << class;
        }
        tx.bytes += before + came - *bytes;
        tx.armed = *waiting != 0;
        true
    }
}

/// a port of these has one order in each class, and needs no random number to send
pub(super) fn is_plain(queues: &[Queue], loss: LossModel) -> bool {
    let is_fifo = |queue: &Queue| queue.discipline == QueueDiscipline::Fifo;
    loss == LossModel::None && queues.iter().all(is_fifo)
}
