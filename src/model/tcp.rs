//! TCP as a simulator needs it: NewReno (RFC 5681, RFC 6582) with the timer of
//! RFC 6298, and DCTCP's use of marks on top, as its paper has it (Alizadeh et al.,
//! SIGCOMM 2010) or as Linux does (`Shrink`).
//! simplified: no handshake, no receive window, no selective acknowledgement, and
//! every segment but a flow's last is full

use super::frame::{Address, Ecn, Frame};
use super::host::{Nic, Transport};
use crate::kernel::{Duration, Time};
use std::collections::BTreeMap;

/// the numbers of one TCP network
#[derive(Clone, Copy, Debug)]
pub struct Config {
    /// payload of a full segment
    pub segment: u32,
    /// headers of a segment, and all of an acknowledgement
    pub header: u32,
    /// segments sent before the first acknowledgement
    pub window: u32,
    /// least time a sender waits for an acknowledgement before it sends again, and the first
    pub patience: Duration,
    /// DCTCP: frames may be marked, and the window shrinks by half the share marked
    pub dctcp: Option<Dctcp>,
    /// delayed acknowledgements (RFC 1122, RFC 5681): a receiver answers every second
    /// segment, and a lone one after this long. keep it below `patience`. with DCTCP it
    /// also answers the segment it holds when the next is marked otherwise (the paper's
    /// Figure 10). `None`: every segment is answered at once
    pub delayed: Option<Duration>,
    /// full segments one acknowledgement counts for at most as the window grows: the limit
    /// of RFC 3465, 1 at least. with 1 a window grows by acknowledgement, as TCP did
    /// before that RFC. Linux has no limit: `u32::MAX`
    pub abc: u32,
    /// how a window grows above its threshold
    pub growth: Growth,
    /// class of every frame at ports
    pub class: u8,
}

/// how a window grows above its threshold, by a segment a round trip (RFC 5681,
/// congestion avoidance)
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Growth {
    /// with every acknowledgement, by the share of a segment that the bytes it counts for
    /// are of the window: that RFC's equation 3 without its rounding, as ns-2 computes it
    Smooth,
    /// by a segment once a window of bytes is counted, the way that RFC recommends
    Stepped {
        /// the count starts again when the window is cut. Linux's does and ns-3's does not
        restart: bool,
    },
}

/// the numbers of DCTCP. `presets` has those of its paper, of Linux and of ns-3
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Dctcp {
    /// the gain of the estimate of the share marked: 1 in 2 to this power
    pub gain: u32,
    /// the share a sender starts from, in parts of 1,024. from all of them, the first cut
    /// halves the window. from none, it changes nothing
    pub start: u32,
    /// how a window shrinks
    pub shrink: Shrink,
    /// segments a window keeps when marks cut it: one at least
    pub least: u32,
}

/// what a DCTCP sender does once marks tell it to shrink its window
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Shrink {
    /// at once, and the window grows again with the next acknowledgement
    AtOnce,
    /// at once, and the window does not grow until everything sent before is acknowledged
    Held,
    /// over the round trip that follows, in step with what is acknowledged (RFC 6937),
    /// and no growth meanwhile
    Spread,
}

/// bytes to send
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct Flow {
    /// receiver
    pub to: Address,
    /// number of the flow at its sender
    pub id: u32,
    /// payload
    pub bytes: u64,
    /// names the path of its frames
    pub entropy: u32,
}

/// header of a TCP frame. `flow` is the number of the flow at its sender
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Segment {
    /// payload: `length` bytes from byte `from` of the flow
    Data {
        /// number of the flow
        flow: u32,
        /// first byte carried
        from: u64,
        /// bytes carried
        length: u32,
        /// when it left the sender
        sent: Time,
    },
    /// every byte before `through` has arrived
    Ack {
        /// number of the flow
        flow: u32,
        /// first byte not yet received
        through: u64,
        /// when the segment it answers left the sender
        sent: Time,
        /// that segment came marked
        marked: bool,
    },
}

/// timer of a TCP host
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Timer {
    /// a sender: flow `flow` may have waited long enough
    Patience {
        /// number of the flow
        flow: u32,
    },
    /// a receiver: the acknowledgement it holds back for flow `flow` of `from` may be due
    Answer {
        /// sender of the flow
        from: Address,
        /// number of the flow at its sender
        flow: u32,
    },
}

/// what a sender writes to the trace
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Event {
    /// the window of a flow shrank
    Cut {
        /// number of the flow at its sender
        flow: u32,
        /// why
        cause: Cause,
        /// the window after, in bytes. for `Shrink::Spread`, the one it comes down to
        window: u64,
    },
    /// a flow is acknowledged in full
    Done {
        /// receiver
        to: Address,
        /// number of the flow at its sender
        flow: u32,
        /// segments sent a second time or more
        again: u32,
        /// times it waited in vain for an acknowledgement
        waits: u32,
        /// from the start of the flow to its last acknowledgement
        took: Duration,
    },
}

/// why a window shrank
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Cause {
    /// marks, by DCTCP
    Marks,
    /// three acknowledgements of the same byte
    Repeats,
    /// no acknowledgement in time
    Silence,
}

/// TCP at one host: its flows out and its flows in
#[derive(Clone)]
pub struct Tcp {
    config: Config,
    sending: BTreeMap<u32, Sender>,
    /// per sender and flow
    receiving: BTreeMap<(Address, u32), Receiver>,
}

#[derive(Clone, Default)]
struct Receiver {
    /// first byte missing
    through: u64,
    /// segments beyond it, by first byte
    beyond: BTreeMap<u64, u32>,
    /// a segment in order whose acknowledgement waits for the next
    held: Option<Held>,
}

#[derive(Clone, Copy)]
struct Held {
    /// when the segment left its sender
    sent: Time,
    marked: bool,
    entropy: u32,
    /// when it is answered if no other segment comes
    due: Time,
}

#[derive(Clone)]
struct Sender {
    flow: Flow,
    began: Time,
    /// first byte not acknowledged
    base: u64,
    /// first byte to send next. below `top` after a wait in vain: it starts again from `base`
    next: u64,
    /// first byte never sent
    top: u64,
    /// bytes it may have unacknowledged
    window: u64,
    /// above it the window grows by a segment a round, below by a segment an acknowledgement
    threshold: u64,
    /// counted above the threshold and not yet in the window. `Growth::Stepped`: bytes.
    /// `Growth::Smooth`: bytes times the segment, less than one byte of window
    counted: u64,
    /// acknowledgements of `base` in a row
    repeats: u32,
    phase: Phase,
    /// no loss is looked for by repeats before `base` reaches this
    after: u64,
    /// smoothed round trip and its variation in picoseconds, once there is a sample
    trip: Option<(u64, u64)>,
    patience: Duration,
    /// when patience ends, if anything is unacknowledged
    deadline: Option<Time>,
    /// a timer is pending for this time
    timer: Option<Time>,
    marks: Marks,
    again: u32,
    waits: u32,
}

/// DCTCP's estimate of the share of bytes marked
#[derive(Clone, Default)]
struct Marks {
    /// the share, in parts of `ONE`
    share: u64,
    /// bytes acknowledged, and those of them marked, since the estimate last changed
    seen: (u64, u64),
    /// the estimate changes when `base` passes this
    until: u64,
    /// no cut for marks before `base` passes this
    cut_until: u64,
}

/// what a sender is in the middle of. one thing at a time
#[derive(Clone)]
enum Phase {
    /// nothing: the window grows
    Open,
    /// marks cut its window, and what it sent before is not all acknowledged: no growth
    Held,
    /// the same, with the window still on its way down
    Reducing(Reducing),
    /// repairing a loss: `next` when it was found
    Repairing(u64),
}

/// a window on its way down to `target`
#[derive(Clone)]
struct Reducing {
    target: u64,
    /// the window it started from
    prior: u64,
    /// bytes acknowledged, and bytes sent, since it started
    delivered: u64,
    out: u64,
}

const ONE: u64 = 1 << 20;
/// RFC 6298 lets patience stop growing at a minute
const LONGEST: Duration = Duration::from_s(60);

impl Config {
    /// 1,500 byte frames, an initial window of 2 segments, every segment answered at once,
    /// growth with every acknowledgement
    pub const fn new(patience: Duration, dctcp: Option<Dctcp>) -> Config {
        Config {
            segment: 1_460,
            header: 40,
            window: 2,
            patience,
            dctcp,
            delayed: None,
            abc: 1,
            growth: Growth::Smooth,
            class: 0,
        }
    }
}

impl Tcp {
    /// TCP with these numbers
    pub fn new(config: Config) -> Tcp {
        Tcp {
            config,
            sending: BTreeMap::new(),
            receiving: BTreeMap::new(),
        }
    }

    /// the window of a flow it sends, in bytes, and DCTCP's share marked in parts of 2^20
    pub fn window(&self, flow: u32) -> Option<(u64, u64)> {
        let sender = self.sending.get(&flow)?;
        Some((sender.window, sender.marks.share))
    }

    /// bytes of a flow it sends that are acknowledged
    pub fn acknowledged(&self, flow: u32) -> Option<u64> {
        Some(self.sending.get(&flow)?.base)
    }

    /// whether a flow it sends is repairing a loss
    pub fn repairing(&self, flow: u32) -> Option<bool> {
        let sender = self.sending.get(&flow)?;
        Some(matches!(sender.phase, Phase::Repairing(_)))
    }
}

impl Sender {
    fn new(config: &Config, flow: Flow, began: Time) -> Sender {
        Sender {
            flow,
            began,
            base: 0,
            next: 0,
            top: 0,
            window: u64::from(config.window) * u64::from(config.segment),
            threshold: u64::MAX,
            counted: 0,
            repeats: 0,
            phase: Phase::Open,
            after: 0,
            trip: None,
            patience: config.patience,
            deadline: None,
            timer: None,
            marks: Marks {
                share: config
                    .dctcp
                    .map_or(0, |dctcp| u64::from(dctcp.start.min(1_024)) * ONE / 1_024),
                ..Marks::default()
            },
            again: 0,
            waits: 0,
        }
    }

    fn frame(&self, config: &Config, from: u64, nic: &Nic<Tcp>) -> Frame<Segment> {
        let length = u64::from(config.segment).min(self.flow.bytes - from) as u32;
        Frame {
            to: self.flow.to,
            from: nic.address(),
            bytes: length + config.header,
            entropy: self.flow.entropy,
            class: config.class,
            ecn: match config.dctcp {
                Some(_) => Ecn::Capable,
                None => Ecn::No,
            },
            trimmable: false,
            trimmed: false,
            header: Segment::Data {
                flow: self.flow.id,
                from,
                length,
                sent: nic.now(),
            },
        }
    }

    /// sends the segments the window has room for
    fn fill(&mut self, config: &Config, nic: &mut Nic<Tcp>) {
        while self.next < self.flow.bytes {
            let end = (self.next + u64::from(config.segment)).min(self.flow.bytes);
            if end > self.base + self.window {
                break;
            }
            self.again += u32::from(self.next < self.top);
            nic.send(self.frame(config, self.next, nic));
            if let Phase::Reducing(reducing) = &mut self.phase {
                reducing.out += end - self.next;
            }
            (self.next, self.top) = (end, self.top.max(end));
        }
        self.wait(nic);
    }

    /// sends the first unacknowledged segment again
    fn repeat(&mut self, config: &Config, nic: &mut Nic<Tcp>) {
        self.again += 1;
        nic.send(self.frame(config, self.base, nic));
    }

    /// keeps a timer pending for the deadline while anything is unacknowledged
    fn wait(&mut self, nic: &mut Nic<Tcp>) {
        if self.base == self.top {
            self.deadline = None;
        } else if self.deadline.is_none() {
            self.deadline = Some(nic.now() + self.patience);
        }
        let Some(deadline) = self.deadline else {
            return;
        };
        if self.timer.is_none_or(|timer| timer > deadline) {
            self.timer = Some(deadline);
            let flow = self.flow.id;
            nic.wake(deadline - nic.now(), Timer::Patience { flow });
        }
    }

    /// RFC 6298, on a round trip measured, in picoseconds
    fn learn(&mut self, trip: u64, least: Duration) {
        let (smooth, varies) = match self.trip {
            None => (trip, trip / 2),
            Some((smooth, varies)) => {
                let off = smooth.abs_diff(trip);
                ((smooth * 7 + trip) / 8, (varies * 3 + off) / 4)
            }
        };
        self.trip = Some((smooth, varies));
        self.patience = Duration::from_ps(smooth + varies * 4).max(least);
    }

    /// DCTCP: counts what an acknowledgement covers, and shrinks the window once a window
    fn marked(
        &mut self,
        config: &Config,
        dctcp: Dctcp,
        bytes: u64,
        marked: bool,
        nic: &mut Nic<Tcp>,
    ) {
        let (marks, gain) = (&mut self.marks, dctcp.gain);
        marks.seen.0 += bytes;
        marks.seen.1 += if marked { bytes } else { 0 };
        if self.base > marks.until {
            let share = marks.seen.1 * ONE / marks.seen.0;
            marks.share = marks.share - (marks.share >> gain) + (share >> gain);
            (marks.seen, marks.until) = ((0, 0), self.top);
        }
        if marked && self.base > marks.cut_until && !matches!(self.phase, Phase::Repairing(_)) {
            marks.cut_until = self.top;
            let less = self.window - (self.window * marks.share / ONE) / 2;
            self.recount(config.growth);
            let segment = u64::from(config.segment);
            let least = u64::from(dctcp.least.max(1)) * segment;
            if dctcp.shrink == Shrink::Spread {
                self.threshold = less.max(least);
                self.phase = Phase::Reducing(Reducing {
                    target: self.threshold,
                    prior: self.window,
                    delivered: 0,
                    out: 0,
                });
                self.reduce(bytes, segment);
            } else {
                self.window = less.max(least);
                self.threshold = self.window;
                if dctcp.shrink == Shrink::Held {
                    self.phase = Phase::Held;
                }
            }
            let (flow, cause, window) = (self.flow.id, Cause::Marks, self.threshold);
            nic.record(|| Event::Cut {
                flow,
                cause,
                window,
            });
        }
    }

    /// RFC 6937 on an acknowledgement of `bytes` while the window is on its way down: as
    /// much may leave as keeps what is unacknowledged falling in step toward the target.
    /// Linux's tcp_cwnd_reduction, in bytes
    fn reduce(&mut self, bytes: u64, segment: u64) {
        let Phase::Reducing(reducing) = &mut self.phase else {
            return;
        };
        reducing.delivered += bytes;
        let flight = self.top - self.base;
        let may = if flight > reducing.target {
            let share = (reducing.delivered * reducing.target).div_ceil(reducing.prior);
            share.saturating_sub(reducing.out)
        } else {
            let behind = reducing.delivered.saturating_sub(reducing.out).max(bytes) + segment;
            behind.min(reducing.target - flight)
        };
        // the first acknowledgement always lets a segment out
        let may = if reducing.out == 0 {
            may.max(segment)
        } else {
            may
        };
        self.window = flight + may;
    }

    /// an acknowledgement counts for `bytes`. below the threshold the window grows by them
    /// (RFC 5681, slow start). `Smooth` is that RFC to the letter. `Stepped` is Linux's
    /// tcp_slow_start and tcp_cong_avoid_ai in bytes: slow start ends at the threshold, and
    /// what is left of the bytes counts above it
    fn grow(&mut self, growth: Growth, bytes: u64, segment: u64) {
        let (above, per) = match growth {
            Growth::Smooth if self.window < self.threshold => {
                self.window += bytes;
                return;
            }
            Growth::Smooth => (bytes.saturating_mul(segment), 1),
            Growth::Stepped { .. } => {
                let below = bytes.min(self.threshold.saturating_sub(self.window));
                self.window += below;
                if bytes == below {
                    return;
                }
                // counted at a larger window: no more than a segment for it
                if self.counted >= self.window {
                    self.counted = 0;
                    self.window += segment;
                }
                (bytes - below, segment)
            }
        };
        self.counted = self.counted.saturating_add(above);
        let windows = self.counted / self.window;
        self.counted -= windows * self.window;
        self.window += windows * per;
    }

    /// the window was cut
    fn recount(&mut self, growth: Growth) {
        if growth == (Growth::Stepped { restart: true }) {
            self.counted = 0;
        }
    }

    fn acknowledged(&mut self, config: &Config, ack: Segment, nic: &mut Nic<Tcp>) -> bool {
        let Segment::Ack {
            through,
            sent,
            marked,
            ..
        } = ack
        else {
            return false;
        };
        let segment = u64::from(config.segment);
        if through > self.base {
            let bytes = through - self.base;
            (self.base, self.next) = (through, self.next.max(through));
            self.deadline = None;
            self.learn((nic.now() - sent).as_ps(), config.patience);
            match self.phase {
                // the loss is repaired
                Phase::Repairing(found) if through >= found => {
                    self.window = self.threshold.min(self.top - self.base + segment);
                    (self.phase, self.repeats) = (Phase::Open, 0);
                }
                // one more segment was lost
                Phase::Repairing(_) => {
                    self.window = self.window.saturating_sub(bytes) + segment;
                    self.repeat(config, nic);
                }
                _ => {
                    self.repeats = 0;
                    // what was sent before the cut is acknowledged
                    let passed = through > self.marks.cut_until;
                    if let (Phase::Reducing(reducing), true) = (&self.phase, passed) {
                        self.window = reducing.target;
                    }
                    if passed {
                        self.phase = Phase::Open;
                    }
                    self.reduce(bytes, segment);
                    // Linux starts the next reduction before it would grow the window
                    let spread = |dctcp: Dctcp| dctcp.shrink == Shrink::Spread;
                    let again = marked && passed && config.dctcp.is_some_and(spread);
                    let held = !matches!(self.phase, Phase::Open) || again;
                    if !held {
                        let abc = u64::from(config.abc.max(1));
                        self.grow(
                            config.growth,
                            bytes.min(segment.saturating_mul(abc)),
                            segment,
                        );
                    }
                }
            }
            if let Some(dctcp) = config.dctcp {
                self.marked(config, dctcp, bytes, marked, nic);
            }
        } else if through == self.base && self.base < self.top {
            self.repeats += 1;
            if matches!(self.phase, Phase::Repairing(_)) {
                self.window += segment;
            } else if self.repeats == 3 && self.base >= self.after {
                self.threshold = ((self.top - self.base) / 2).max(2 * segment);
                self.window = self.threshold + 3 * segment;
                self.recount(config.growth);
                (self.phase, self.after) = (Phase::Repairing(self.top), self.top);
                let (flow, cause, window) = (self.flow.id, Cause::Repeats, self.threshold);
                nic.record(|| Event::Cut {
                    flow,
                    cause,
                    window,
                });
                self.repeat(config, nic);
            }
        }
        self.fill(config, nic);
        self.base == self.flow.bytes
    }

    /// a timer came. if the deadline has passed it waited in vain: back to the first
    /// unacknowledged byte with a window of one segment, and twice the patience
    fn waited(&mut self, config: &Config, nic: &mut Nic<Tcp>) {
        if self.timer.is_some_and(|timer| timer <= nic.now()) {
            self.timer = None;
        }
        if self.deadline.is_some_and(|deadline| deadline <= nic.now()) {
            let segment = u64::from(config.segment);
            self.waits += 1;
            self.threshold = ((self.top - self.base) / 2).max(2 * segment);
            self.window = segment;
            self.recount(config.growth);
            (self.phase, self.repeats, self.after) = (Phase::Open, 0, self.top);
            self.next = self.base;
            self.patience = (self.patience * 2).min(LONGEST);
            self.deadline = None;
            let (flow, cause, window) = (self.flow.id, Cause::Silence, self.window);
            nic.record(|| Event::Cut {
                flow,
                cause,
                window,
            });
        }
        self.fill(config, nic);
    }
}

impl Transport for Tcp {
    type Header = Segment;
    type Wake = Timer;
    type Start = Flow;
    type Record = Event;

    fn start(&mut self, flow: Flow, nic: &mut Nic<Tcp>) {
        let mut sender = Sender::new(&self.config, flow, nic.now());
        sender.fill(&self.config, nic);
        if flow.bytes == 0 {
            let (to, flow, took) = (flow.to, flow.id, Duration::ZERO);
            return nic.record(|| Event::Done {
                to,
                flow,
                again: 0,
                waits: 0,
                took,
            });
        }
        self.sending.insert(flow.id, sender);
    }

    fn receive(&mut self, frame: Frame<Segment>, nic: &mut Nic<Tcp>) {
        match frame.header {
            Segment::Data {
                flow,
                from,
                length,
                sent,
            } => {
                let receiver = self.receiving.entry((frame.from, flow)).or_default();
                let before = receiver.through;
                // the next segment, with none waiting beyond it
                let in_order = from == before && receiver.beyond.is_empty();
                if from > before {
                    receiver.beyond.insert(from, length);
                } else if from + u64::from(length) > before {
                    receiver.through = from + u64::from(length);
                    while let Some((first, length)) = receiver.beyond.pop_first() {
                        if first > receiver.through {
                            receiver.beyond.insert(first, length);
                            break;
                        }
                        receiver.through = receiver.through.max(first + u64::from(length));
                    }
                }
                let marked = frame.ecn == Ecn::Congested;
                let (through, held) = (receiver.through, receiver.held.take());
                let answer = |nic: &mut Nic<Tcp>, through, sent, marked| {
                    nic.send(Frame {
                        to: frame.from,
                        from: nic.address(),
                        bytes: self.config.header,
                        entropy: frame.entropy,
                        class: self.config.class,
                        ecn: Ecn::No,
                        trimmable: false,
                        trimmed: false,
                        header: Segment::Ack {
                            flow,
                            through,
                            sent,
                            marked,
                        },
                    });
                };
                // the one held is answered with its own mark if this one's differs
                let pair = match held {
                    Some(held) if held.marked != marked => {
                        answer(nic, before, held.sent, held.marked);
                        None
                    }
                    held => held,
                };
                match (self.config.delayed, in_order, pair) {
                    // the first of a pair waits for the second
                    (Some(wait), true, None) => {
                        let due = nic.now() + wait;
                        let entropy = frame.entropy;
                        receiver.held = Some(Held {
                            sent,
                            marked,
                            entropy,
                            due,
                        });
                        let from = frame.from;
                        nic.wake(wait, Timer::Answer { from, flow });
                    }
                    // the second answers for both. out of order, every segment is answered
                    (_, _, pair) => {
                        let sent = pair.map_or(sent, |first| first.sent);
                        answer(nic, through, sent, marked);
                    }
                }
            }
            ack @ Segment::Ack { flow, .. } => {
                let Some(sender) = self.sending.get_mut(&flow) else {
                    return;
                };
                if sender.acknowledged(&self.config, ack, nic) {
                    let done = Event::Done {
                        to: sender.flow.to,
                        flow,
                        again: sender.again,
                        waits: sender.waits,
                        took: nic.now() - sender.began,
                    };
                    nic.record(|| done);
                    self.sending.remove(&flow);
                }
            }
        }
    }

    fn wake(&mut self, timer: Timer, nic: &mut Nic<Tcp>) {
        match timer {
            Timer::Patience { flow } => {
                if let Some(sender) = self.sending.get_mut(&flow) {
                    sender.waited(&self.config, nic);
                }
            }
            Timer::Answer { from, flow } => {
                let Some(receiver) = self.receiving.get_mut(&(from, flow)) else {
                    return;
                };
                // a timer of a segment answered since is left to pass
                if let Some(held) = receiver.held.filter(|held| held.due <= nic.now()) {
                    receiver.held = None;
                    nic.send(Frame {
                        to: from,
                        from: nic.address(),
                        bytes: self.config.header,
                        entropy: held.entropy,
                        class: self.config.class,
                        ecn: Ecn::No,
                        trimmable: false,
                        trimmed: false,
                        header: Segment::Ack {
                            flow,
                            through: receiver.through,
                            sent: held.sent,
                            marked: held.marked,
                        },
                    });
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SEGMENT: u64 = 1_460;

    /// a sender with nine segments unacknowledged and its window on the way down to seven
    fn nine_to_seven() -> Sender {
        let config = Config::new(Duration::from_ms(10), None);
        let flow = Flow {
            to: Address { switch: 0, port: 0 },
            id: 0,
            bytes: u64::MAX,
            entropy: 0,
        };
        let mut sender = Sender::new(&config, flow, Time::ZERO);
        (sender.window, sender.top) = (9 * SEGMENT, 9 * SEGMENT);
        sender.phase = Phase::Reducing(Reducing {
            target: 7 * SEGMENT,
            prior: 9 * SEGMENT,
            delivered: 0,
            out: 0,
        });
        sender
    }

    /// one segment is acknowledged, and what the window then allows is sent, as `fill` would
    fn acknowledge(sender: &mut Sender) -> u64 {
        sender.base += SEGMENT;
        sender.reduce(SEGMENT, SEGMENT);
        let sent = (sender.base + sender.window - sender.top) / SEGMENT;
        sender.top += sent * SEGMENT;
        if let Phase::Reducing(reducing) = &mut sender.phase {
            reducing.out += sent * SEGMENT;
        }
        sent
    }

    /// a sender in congestion avoidance with a window of `segments`
    fn avoiding(segments: u64) -> Sender {
        let mut sender = nine_to_seven();
        (sender.phase, sender.threshold) = (Phase::Open, SEGMENT);
        sender.window = segments * SEGMENT;
        sender
    }

    /// RFC 5681, equation 3, with nothing rounded away. at 1,000 segments an
    /// acknowledgement is worth 1.46 bytes. 100 of them: 213,160,000 over a window
    /// that goes from 1,460,000 to 1,460,145 is 145.99 bytes
    #[test]
    fn a_smooth_window_loses_no_part_of_a_byte() {
        let mut sender = avoiding(1_000);
        for _ in 0..100 {
            sender.grow(Growth::Smooth, SEGMENT, SEGMENT);
        }
        assert_eq!(sender.window, 1_000 * SEGMENT + 145);
        // below the threshold every byte counts, and a segment may carry the window past it
        sender.threshold = sender.window + 1;
        sender.grow(Growth::Smooth, SEGMENT, SEGMENT);
        assert_eq!(sender.window, 1_001 * SEGMENT + 145);
    }

    /// Linux's way: a segment once a window is acknowledged, ten acknowledgements at ten
    /// segments and eleven at eleven
    #[test]
    fn a_stepped_window_grows_once_a_window_is_acknowledged() {
        let stepped = Growth::Stepped { restart: true };
        let mut sender = avoiding(10);
        for acknowledged in 1..=21 {
            sender.grow(stepped, SEGMENT, SEGMENT);
            let grown = [0, 10, 21].iter().filter(|at| **at <= acknowledged).count() as u64 - 1;
            assert_eq!(sender.window, (10 + grown) * SEGMENT, "{acknowledged}");
        }
        // slow start ends at the threshold, and the rest of the bytes count above it
        let mut sender = avoiding(3);
        sender.threshold = 3 * SEGMENT + 730;
        sender.grow(stepped, SEGMENT, SEGMENT);
        assert_eq!((sender.window, sender.counted), (3 * SEGMENT + 730, 730));
        // a cut starts the count again in Linux and not in ns-3
        for (restart, left) in [(true, 0), (false, 730)] {
            let mut cut = sender.clone();
            cut.recount(Growth::Stepped { restart });
            assert_eq!(cut.counted, left);
        }
        // what was counted at a larger window is worth one segment and no more
        let mut sender = avoiding(4);
        sender.counted = 9 * SEGMENT;
        sender.grow(stepped, SEGMENT, SEGMENT);
        assert_eq!((sender.window, sender.counted), (5 * SEGMENT, SEGMENT));
    }

    /// RFC 6937 by hand, nine segments to seven. the first acknowledgement lets one segment
    /// out. after the second, 7/9 of 2,920 bytes is 2,271.1, so 2,272 may have left and
    /// 1,460 have: 812 more, not a segment. the third finds seven unacknowledged, which is
    /// the target, and from then on every acknowledgement lets one out
    #[test]
    fn a_window_comes_down_in_step_with_what_is_acknowledged() {
        let mut sender = nine_to_seven();
        assert_eq!(acknowledge(&mut sender), 1);
        assert_eq!(sender.window, 9 * SEGMENT);
        assert_eq!(acknowledge(&mut sender), 0);
        assert_eq!(sender.window, 8 * SEGMENT + 812);
        assert_eq!(acknowledge(&mut sender), 0);
        assert_eq!(sender.window, 7 * SEGMENT);
        for _ in 0..5 {
            assert_eq!(acknowledge(&mut sender), 1);
            assert_eq!(sender.window, 7 * SEGMENT);
        }
    }

    /// below the target a window catches up by what was acknowledged and not yet sent for,
    /// or by this acknowledgement if that is more, and one segment: never all at once
    #[test]
    fn a_window_below_its_target_catches_up_slowly() {
        // five of the nine are acknowledged at once and nothing was sent: four are left,
        // three short of seven
        let mut sender = nine_to_seven();
        sender.base = 5 * SEGMENT;
        sender.reduce(5 * SEGMENT, SEGMENT);
        assert_eq!(sender.window, 7 * SEGMENT);
        // three unacknowledged, and as much was sent as acknowledged. one more is
        // acknowledged: one for it and one more may leave, not the four it is short
        let mut sender = nine_to_seven();
        sender.base = 6 * SEGMENT;
        if let Phase::Reducing(reducing) = &mut sender.phase {
            (reducing.delivered, reducing.out) = (2 * SEGMENT, 3 * SEGMENT);
        }
        sender.reduce(SEGMENT, SEGMENT);
        assert_eq!(sender.window, 3 * SEGMENT + 2 * SEGMENT);
    }
}
