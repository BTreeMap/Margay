//! a visit in which packets of one class come to a short queue. they leave in the order they
//! came, so when each does takes no look at the queue, and what each finds there takes none
//! either:
//!
//! all that a packet finds in the queue is gone by the time it leaves, so that is no more than
//! fits into its wait. all that one leaves behind, but for the last of these, is gone by the time
//! that the last leaves, which was there already: that fits into the wait of the last. beside
//! these there is one packet on the wire. so if none waits for longer than the bytes of the least
//! limit take, less those of 2 packets, then none is marked, cut or dropped

use super::sweep::{Serialization, packet_at};
use super::{Limits, Port, Queued};
use crate::kernel::{Group, Onward, Place, Time};
use crate::model::packet::Frame;

/// packets that leave one after the other
#[derive(Clone, Copy)]
struct Turns {
    wire: Serialization,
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
        let arrival;
        (arrival, self.free_at) = self.wire.send(now, bytes);
        Onward {
            now: Time::from_ps(now),
            arrival: Time::from_ps(arrival),
            place,
        }
    }
}

impl Port {
    /// all that a plain port does up to `until`, if that takes no look at the queue. what leaves is
    /// in `onward` then, and has to be sent. else it does nothing, and returns false
    #[inline(always)]
    pub(in crate::model) fn calm(
        &mut self,
        arrivals: &mut Group<Frame>,
        until: Time,
        onward: &mut Vec<Onward>,
    ) -> bool {
        onward.clear();
        let Port {
            waiting,
            held,
            queued: bytes,
            tx,
            queues,
            ..
        } = self;
        let profile = &*tx.profile;
        let Some((_, first)) = arrivals.get(0) else {
            return false;
        };
        let first = arrivals.note(first);
        let class = (first >> 16) as usize;
        let Some(Limits { calm, .. }) = profile.classes.get(class) else {
            return false;
        };
        if *held != 0 || *waiting & !(1 << class) != 0 {
            return false;
        }
        // bits that are not the same in all notes, all bytes, and when the last came
        let (mut other, mut came, mut last) = (0, 0, Time::ZERO);
        for (time, place) in arrivals.places() {
            let note = arrivals.note(place);
            other |= note ^ first;
            came += u64::from(note & 0xffff);
            last = time;
        }
        let wire = profile.wire;
        let mut turns = Turns {
            wire,
            free_at: tx.free_at.as_ps(),
            wait: wire.time(*bytes),
        };
        // the last waits for about as long, if the wire is never free before
        let ahead = (turns.free_at + wire.time(*bytes + came)).saturating_sub(last.as_ps());
        if other >> 16 != 0 || turns.wait.max(ahead) > *calm {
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
        if turns.wait + wire.time(2 * u64::from(most)) + rounded > *calm {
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
            let free_at = last.now.as_ps() + wire.takes(bytes);
            (tx.free_at, tx.until) = wire.ends(free_at);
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
                let (packet, headers) = packet_at(arrivals, place);
                *bytes += u64::from(packet.bytes());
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
