//! a visit in which few bytes are in a port: with the packet on the wire they are no more than
//! any packet may find without being marked, cut or dropped. so none needs a look at how long a
//! queue is, and most never enter one. what comes is in order for each class, and the port goes
//! by strict priority between these

use super::sweep::{Serialization, ones};
use super::{Class, Port, Queued};
use crate::kernel::{Due, Duration, Group, OutEdge, Outbox, Time};
use crate::model::packet::Frame;

/// with more classes in one visit a port looks at its queues
const MOST: usize = 8;

/// what the loops need. times are in ps after `base`
#[derive(Clone, Copy)]
struct Visit<'a> {
    arrivals: &'a Group<'a, Frame>,
    base: u64,
    until: u64,
    wire: &'a Serialization,
    edge: OutEdge,
}

/// what a port has sent
struct Sent {
    /// when the next may begin
    free_at: u64,
    packets: usize,
    /// bytes and class of the last
    last: (u32, u8),
    /// bytes that have come and stay, without those that were there and have left
    stay: u64,
}

impl Port {
    /// all that a plain port does up to `until`, if it is such a visit. else it does nothing, and
    /// returns false
    #[inline(never)]
    pub(in crate::model) fn calm<B, R>(
        &mut self,
        arrivals: &Group<Frame>,
        until: Time,
        out: &mut Outbox<Frame, B, R>,
    ) -> bool {
        let Port {
            waiting,
            held,
            queued,
            tx,
            queues,
            ..
        } = self;
        let profile = &*tx.profile;
        let here = arrivals.kinds() | u64::from(*waiting);
        let all = *queued + arrivals.size() + u64::from(tx.on_wire);
        // the first says that one is no packet, or has no queue
        if here >> profile.classes.len() != 0 || all > profile.quiet {
            return false;
        }
        let base = arrivals.base().as_ps();
        let visit = Visit {
            arrivals,
            base,
            until: until.as_ps() - base,
            wire: &profile.wire,
            edge: OutEdge(tx.number.into()),
        };
        let mut sent = Sent {
            free_at: tx.free_at.as_ps().saturating_sub(base),
            packets: 0,
            last: (0, 0),
            stay: 0,
        };
        // those that may send, without the first and the second
        let open = here & !u64::from(*held);
        let others = open & open.wrapping_sub(1);
        let more = others & others.wrapping_sub(1);
        if others == 0 {
            if open != 0 {
                visit.one_class(queues, open.trailing_zeros() as usize, &mut sent, out);
            }
        } else if more == 0 {
            visit.by_priority::<2, _, _>(queues, open, &mut sent, out);
        } else if open.count_ones() as usize <= MOST {
            visit.by_priority::<MOST, _, _>(queues, open, &mut sent, out);
        } else {
            return false;
        }
        for class in ones(arrivals.kinds() & !open) {
            sent.stay += visit.stay(&mut queues[class], arrivals.dues(class));
        }
        if *waiting != 0 || sent.packets < arrivals.len() {
            for class in ones(here) {
                let waits = !queues[class].packets.is_empty();
                *waiting = *waiting & !(1 << class) | u32::from(waits) << class;
            }
        }
        if sent.packets > 0 {
            (tx.free_at, tx.until) = profile.wire.ends(base + sent.free_at);
            (tx.on_wire, tx.class) = (sent.last.0 as u16, sent.last.1);
            tx.packets += sent.packets as u64;
        }
        tx.bytes = (tx.bytes + arrivals.size()).wrapping_sub(sent.stay);
        *queued = queued.wrapping_add(sent.stay);
        tx.armed = *waiting & !*held != 0;
        true
    }
}

impl Visit<'_> {
    /// a packet that comes. all do that are here
    #[inline(always)]
    fn packet(&self, due: Due) -> Queued {
        match self.arrivals.message(due.place()) {
            (Frame::Packet(packet), Some(headers)) => Queued {
                packet: *packet,
                headers,
            },
            _ => unreachable!("a packet"),
        }
    }

    /// queues packets of a class. returns their bytes
    fn stay(&self, queue: &mut Class, line: &[Due]) -> u64 {
        let before = queue.bytes;
        queue.packets.extend(line.iter().map(|due| {
            let queued = self.packet(*due);
            queue.bytes += u64::from(queued.packet.bytes());
            queued
        }));
        queue.bytes - before
    }

    /// all that may be sent is of one class
    // a function for itself: the loop needs all registers
    #[inline(never)]
    fn one_class<B, R>(
        &self,
        queues: &mut [Class],
        class: usize,
        sent: &mut Sent,
        out: &mut Outbox<Frame, B, R>,
    ) {
        let queue = &mut queues[class];
        let line = self.arrivals.dues(class);
        let mut free_at = self.base + sent.free_at;
        let until = self.base + self.until;
        if !queue.packets.is_empty() {
            let before = queue.bytes;
            let first = queue
                .packets
                .iter()
                .map_while(|Queued { packet, headers }| {
                    let now = free_at;
                    if now > until {
                        return None;
                    }
                    let (takes, delay) = self.wire.of(packet.bytes());
                    free_at = now + takes;
                    queue.bytes -= u64::from(packet.bytes());
                    let frame = Frame::Packet(*packet);
                    Some((Time::from_ps(now), delay, frame, Some(*headers)))
                });
            let drained = out.send_all(self.edge, first);
            if let Some(last) = drained.checked_sub(1) {
                sent.last = (queue.packets[last].packet.bytes(), class as u8);
                sent.packets = drained;
                sent.stay = queue.bytes.wrapping_sub(before);
                queue.packets.drain(..drained);
            }
        }
        let mut passed = 0;
        if queue.packets.is_empty() {
            passed = out.send_line(self.edge, self.arrivals, line, |came, message| {
                let now = free_at.max(came.as_ps());
                let Frame::Packet(packet) = message else {
                    return None;
                };
                if now > until {
                    return None;
                }
                let (takes, delay) = self.wire.of(packet.bytes());
                free_at = now + takes;
                Some((Duration::from_ps(now - came.as_ps()), delay))
            });
            if let Some(last) = passed.checked_sub(1) {
                sent.last = (self.packet(line[last]).packet.bytes(), class as u8);
                sent.packets += passed;
            }
        }
        sent.free_at = free_at - self.base;
        if passed < line.len() {
            let stay = self.stay(queue, &line[passed..]);
            sent.stay = sent.stay.wrapping_add(stay);
        }
    }

    /// it is of `K` classes at most: `open` has a bit for each
    #[inline(never)]
    fn by_priority<const K: usize, B, R>(
        &self,
        queues: &mut [Class],
        open: u64,
        sent: &mut Sent,
        out: &mut Outbox<Frame, B, R>,
    ) {
        let first = |line: &[Due]| line.first().copied().unwrap_or(Due::NEVER);
        let (mut classes, mut lines) = ([0; K], [&[][..]; K]);
        let mut left = 0;
        for ((at, line), class) in classes.iter_mut().zip(&mut lines).zip(ones(open)) {
            (*at, *line) = (class, self.arrivals.dues(class));
            left += queues[class].packets.len();
        }
        let mut heads = lines.map(first);
        let (mut free_at, mut last) = (sent.free_at, sent.last);
        // as long as one waits from before, so does the port not wait for one that comes
        if left > 0 {
            let stay = &mut sent.stay;
            let waits = std::iter::from_fn(|| {
                let now = free_at;
                if left == 0 || now > self.until {
                    return None;
                }
                let at = (0..K).find(|at| {
                    !queues[classes[*at]].packets.is_empty() || heads[*at].after() <= now
                })?;
                let queue = &mut queues[classes[at]];
                let next = match queue.packets.pop_front() {
                    Some(queued) => {
                        let bytes = u64::from(queued.packet.bytes());
                        queue.bytes -= bytes;
                        *stay = stay.wrapping_sub(bytes);
                        left -= 1;
                        queued
                    }
                    None => {
                        let next = self.packet(heads[at]);
                        lines[at] = &lines[at][1..];
                        heads[at] = first(lines[at]);
                        next
                    }
                };
                let Queued { packet, headers } = next;
                last = (packet.bytes(), packet.class());
                let (takes, delay) = self.wire.of(packet.bytes());
                free_at = now + takes;
                let now = Time::from_ps(self.base + now);
                Some((now, delay, Frame::Packet(packet), Some(headers)))
            });
            sent.packets = out.send_all(self.edge, waits);
        }
        if left == 0 {
            let come = std::iter::from_fn(|| {
                let (mut at, mut next) = (0, heads[0]);
                for (other, head) in heads.iter().enumerate().skip(1) {
                    if *head < next {
                        (at, next) = (other, *head);
                    }
                }
                let mut now = next.after();
                if now < free_at {
                    // some wait by then
                    now = free_at;
                    at = heads.iter().position(|head| head.after() <= now)?;
                    next = heads[at];
                }
                // `Due::NEVER` is later than any
                if now > self.until {
                    return None;
                }
                let Frame::Packet(packet) = self.arrivals.message(next.place()).0 else {
                    return None;
                };
                lines[at] = &lines[at][1..];
                heads[at] = first(lines[at]);
                last = (packet.bytes(), packet.class());
                let (takes, delay) = self.wire.of(packet.bytes());
                free_at = now + takes;
                Some((Time::from_ps(self.base + now), delay, next.place()))
            });
            sent.packets += out.send_on(self.edge, self.arrivals, come);
        }
        (sent.free_at, sent.last) = (free_at, last);
        for (class, line) in classes.into_iter().zip(lines) {
            if !line.is_empty() {
                let stay = self.stay(&mut queues[class], line);
                sent.stay = sent.stay.wrapping_add(stay);
            }
        }
    }
}
