//! the sending end of a link: queues by class, one frame on the wire at a time.
//! simplified: every frame costs the same preamble and gap, though real ports
//! align frames to 8 bytes and let the gap vary around 12

use super::frame::{Ecn, Frame};
use super::random::Random;
use super::{Record, Signal};
use crate::kernel::{Duration, Outbox, Outgoing, Time};
use std::collections::VecDeque;
use std::num::NonZeroU64;

/// time a signal takes through `metres` of glass or copper: about 5 ns a metre
pub const fn cable(metres: u64) -> Duration {
    Duration::from_ps(5_000 * metres)
}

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
    /// frames that do not reach the far end
    pub loss: Loss,
}

/// frames a line loses. simplified: by frame, whatever its length, where bit errors
/// lose long frames more often
#[derive(Clone, Copy, PartialEq, Eq, Default, Debug)]
pub enum Loss {
    /// none
    #[default]
    None,
    /// every frame whose count on this line is a multiple of this
    Every(NonZeroU64),
    /// each frame by itself, with this chance in 2^32
    Chance(u32),
}

impl From<Line> for [Line; 2] {
    /// the same line both ways
    fn from(line: Line) -> [Line; 2] {
        [line, line]
    }
}

/// one queue of a port
#[derive(Clone, Copy, Debug)]
pub struct Class {
    /// bytes it holds at most, the frame on the wire counted until its last bit has left
    pub limit: u64,
    /// marks capable frames by the bytes queued
    pub mark: Option<Mark>,
    /// what happens to a trimmable frame when one does not fit
    pub trim: Option<Trim>,
}

/// marking for congestion by the length of a queue
#[derive(Clone, Copy, Debug)]
pub struct Mark {
    /// no frame is marked at this many bytes or fewer
    pub none: u64,
    /// every frame is marked above this many. in between, in proportion
    pub all: u64,
    /// the bytes a frame finds as it arrives, as DCTCP asks. otherwise the bytes
    /// it leaves behind as it goes on the wire, as Ultra Ethernet asks
    pub on_arrival: bool,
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
    /// frames put on the wire that the line lost
    pub lost: u64,
}

/// sending end of a link
#[derive(Clone)]
pub struct Port<H> {
    number: u32,
    line: Line,
    classes: Vec<(Class, VecDeque<Frame<H>>, u64)>,
    /// bytes of a frame the far end waits for before it acts on the frame
    head: u32,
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
            head: u32::MAX,
            free_at: Time::ZERO,
            leaving: (Time::ZERO, 0, 0),
            armed: false,
            random,
            counts: Counts::default(),
        }
    }

    /// the same port to an end that acts on a frame once `bytes` of it have arrived, as a
    /// switch that cuts through does. the end must send no faster than it receives
    pub fn heard_after(mut self, bytes: u32) -> Port<H> {
        self.head = bytes;
        self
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
        let found = self.found(now, frame.class);
        self.mark(true, found, &mut frame);
        let (_, queue, held) = &mut self.classes[usize::from(frame.class)];
        *held += u64::from(frame.bytes);
        queue.push_back(frame);
        self.arm(now, out);
        offer
    }

    /// on the timer `Free` of this port: the next frame goes on the wire
    pub fn free<W, S, R>(&mut self, now: Time, out: &mut Outbox<Signal<H, W, S>, Record<R>>) {
        self.armed = false;
        let Some((_, queue, held)) =
            (self.classes.iter_mut()).find(|(_, queue, _)| !queue.is_empty())
        else {
            return;
        };
        let Some(mut frame) = queue.pop_front() else {
            return;
        };
        *held -= u64::from(frame.bytes);
        let left = *held;
        self.mark(false, left, &mut frame);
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
            loss,
        } = self.line;
        let sent = byte * u64::from(preamble + frame.bytes);
        self.free_at = now + sent + byte * u64::from(gap);
        self.leaving = (now + sent, frame.class, frame.bytes);
        self.counts.frames += 1;
        self.counts.bytes += u64::from(frame.bytes);
        // a lost frame takes its time on the wire all the same
        let lost = match loss {
            Loss::None => false,
            Loss::Every(nth) => self.counts.frames.is_multiple_of(nth.get()),
            Loss::Chance(chance) => self.random.below(1 << 32) < u64::from(chance),
        };
        if lost {
            self.counts.lost += 1;
            return out.record(|| Record::Lost {
                to: frame.to,
                from: frame.from,
                bytes: frame.bytes,
            });
        }
        let heard = byte * u64::from(preamble + frame.bytes.min(self.head));
        out.send(Outgoing(self.number), heard + reach, Signal::Frame(frame));
    }

    fn fits(&self, now: Time, frame: &Frame<H>) -> bool {
        (self.classes.get(usize::from(frame.class))).is_some_and(|(class, ..)| {
            self.found(now, frame.class) + u64::from(frame.bytes) <= class.limit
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

    /// marks `frame` if its class marks at this moment and `bytes` are enough
    fn mark(&mut self, arriving: bool, bytes: u64, frame: &mut Frame<H>) {
        let class = self.classes.get(usize::from(frame.class));
        let Some(Mark { none, all, .. }) = class
            .and_then(|(class, ..)| class.mark)
            .filter(|mark| mark.on_arrival == arriving && frame.ecn == Ecn::Capable)
        else {
            return;
        };
        if bytes > none && (bytes > all || self.random.below(all - none) < bytes - none) {
            frame.ecn = Ecn::Congested;
            self.counts.marked += 1;
        }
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
