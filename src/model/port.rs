//! the sending end of a link: queues by class, one frame on the wire at a time.
//! simplified: every frame costs the same preamble and gap, though real ports
//! align frames to 8 bytes and let the gap vary around 12

use super::frame::{Ecn, Frame};
use super::random::Random;
use super::{Record, Signal};
use crate::kernel::{Duration, Outbox, Outgoing, Time};
use std::collections::VecDeque;

/// speed and framing of a link
#[derive(Clone, Copy, Debug)]
pub struct Line {
    /// time of one byte: 10 ps at 800 Gb/s
    pub byte: Duration,
    /// bytes before each frame. Ethernet: 8
    pub preamble: u32,
    /// idle bytes after each frame. Ethernet: 12 on average
    pub gap: u32,
    /// cable, plus what the far end takes before the frame can be queued there
    pub reach: Duration,
}

/// one queue of a port
#[derive(Clone, Copy, Debug)]
pub struct Class {
    /// bytes it holds at most, the frame on the wire counted until its last bit has left
    pub limit: u64,
    /// marks a capable frame that leaves more than the second behind,
    /// none that leaves the first or less, in between in proportion
    pub mark: Option<(u64, u64)>,
    /// what happens to a trimmable frame when one does not fit
    pub trim: Option<Trim>,
}

/// cutting a frame to its headers where it would be dropped
#[derive(Clone, Copy, Debug)]
pub struct Trim {
    /// length left
    pub bytes: u32,
    /// class the cut frame is queued in
    pub class: u8,
    /// half the time, cut the newest frame queued and queue the arrival in its place.
    /// without it the first flows to fill a queue keep it
    pub newest: bool,
}

/// what a port did with a frame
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
    /// frames put on the wire
    pub frames: u64,
    /// their bytes
    pub bytes: u64,
    /// frames marked
    pub marked: u64,
    /// frames cut to their headers
    pub trimmed: u64,
    /// frames dropped
    pub dropped: u64,
}

/// sending end of a link
#[derive(Clone)]
pub struct Port<H> {
    number: u32,
    line: Line,
    classes: Vec<(Class, VecDeque<Frame<H>>, u64)>,
    /// when the frame on the wire has left, gap included
    free_at: Time,
    /// the frame on the wire: when its last bit leaves, its class, its bytes.
    /// it holds its place in the class until then
    leaving: (Time, u8, u32),
    /// a `Free` timer is pending
    armed: bool,
    random: Random,
    counts: Counts,
}

impl<H> Port<H> {
    /// port `number` of its node, sending on the outgoing edge of that number
    pub fn new(number: u32, line: Line, classes: &[Class], random: Random) -> Port<H> {
        Port {
            number,
            line,
            classes: classes
                .iter()
                .map(|class| (*class, VecDeque::new(), 0))
                .collect(),
            free_at: Time::ZERO,
            leaving: (Time::ZERO, 0, 0),
            armed: false,
            random,
            counts: Counts::default(),
        }
    }

    /// sends `frame` now if the wire is free, else queues it, trims it or drops it
    pub fn offer<W, S, R>(
        &mut self,
        now: Time,
        mut frame: Frame<H>,
        out: &mut Outbox<Signal<H, W, S>, Record<R>>,
    ) -> Offer {
        if now >= self.free_at && !self.armed {
            self.put(now, frame, out);
            return Offer::Taken;
        }
        let mut offer = Offer::Taken;
        if !self.fits(now, &frame) {
            let class = self.classes.get_mut(usize::from(frame.class));
            let Some((
                Class {
                    trim: Some(trim), ..
                },
                queue,
                held,
            )) = class
            else {
                return self.lose(frame, out);
            };
            if !frame.trimmable || frame.trimmed {
                return self.lose(frame, out);
            }
            let trim = *trim;
            offer = Offer::Trimmed;
            let fits_in_place = |newest: &Frame<H>| newest.trimmable && newest.bytes >= frame.bytes;
            if trim.newest && self.random.below(2) == 0 && queue.back().is_some_and(fits_in_place) {
                let newest = queue.back_mut().expect("checked");
                *held -= u64::from(newest.bytes - frame.bytes);
                std::mem::swap(&mut frame, newest);
                offer = Offer::Taken;
            }
            frame.bytes = frame.bytes.min(trim.bytes);
            (frame.class, frame.trimmed) = (trim.class, true);
            if !self.fits(now, &frame) {
                return self.lose(frame, out);
            }
            self.counts.trimmed += 1;
            let (to, from) = (frame.to, frame.from);
            out.record(|| Record::Trimmed { to, from });
        }
        let (_, queue, held) = &mut self.classes[usize::from(frame.class)];
        *held += u64::from(frame.bytes);
        queue.push_back(frame);
        self.arm(now, out);
        offer
    }

    /// on the timer `Free` of this port: the next frame goes on the wire
    pub fn free<W, S, R>(&mut self, now: Time, out: &mut Outbox<Signal<H, W, S>, Record<R>>) {
        self.armed = false;
        let Some((class, queue, held)) =
            (self.classes.iter_mut()).find(|(_, queue, _)| !queue.is_empty())
        else {
            return;
        };
        let Some(mut frame) = queue.pop_front() else {
            return;
        };
        *held -= u64::from(frame.bytes);
        let marked = match class.mark {
            _ if frame.ecn != Ecn::Capable => false,
            Some((none, all)) if *held > none => {
                *held > all || self.random.below(all - none) < *held - none
            }
            _ => false,
        };
        if marked {
            frame.ecn = Ecn::Congested;
            self.counts.marked += 1;
        }
        self.put(now, frame, out);
        if self.backlog() > 0 {
            self.arm(now, out);
        }
    }

    /// asks for the timer `Free` when the wire is next free
    pub fn arm<W, S, R>(&mut self, now: Time, out: &mut Outbox<Signal<H, W, S>, Record<R>>) {
        if !self.armed && self.free_at > now {
            self.armed = true;
            out.timer(self.free_at - now, Signal::Free(self.number));
        }
    }

    /// bytes queued, the frame on the wire not counted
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
        frame: Frame<H>,
        out: &mut Outbox<Signal<H, W, S>, Record<R>>,
    ) {
        let Line {
            byte,
            preamble,
            gap,
            reach,
        } = self.line;
        let sent = byte * u64::from(preamble + frame.bytes);
        self.free_at = now + sent + byte * u64::from(gap);
        self.leaving = (now + sent, frame.class, frame.bytes);
        self.counts.frames += 1;
        self.counts.bytes += u64::from(frame.bytes);
        out.send(Outgoing(self.number), sent + reach, Signal::Frame(frame));
    }

    fn fits(&self, now: Time, frame: &Frame<H>) -> bool {
        let (until, class, bytes) = self.leaving;
        let leaving = if now < until && class == frame.class {
            u64::from(bytes)
        } else {
            0
        };
        (self.classes.get(usize::from(frame.class)))
            .is_some_and(|(class, _, held)| held + leaving + u64::from(frame.bytes) <= class.limit)
    }

    fn lose<W, S, R>(
        &mut self,
        frame: Frame<H>,
        out: &mut Outbox<Signal<H, W, S>, Record<R>>,
    ) -> Offer {
        self.counts.dropped += 1;
        out.record(|| Record::Dropped {
            to: frame.to,
            from: frame.from,
            bytes: frame.bytes,
        });
        Offer::Dropped
    }
}
