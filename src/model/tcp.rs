//! TCP as a simulator needs it: NewReno (RFC 5681, RFC 6582) with the timer of
//! RFC 6298, and DCTCP's use of marks (Alizadeh et al., SIGCOMM 2010) on top.
//! simplified: no handshake, no receive window, no selective or delayed
//! acknowledgement, and every segment but a flow's last is full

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
    /// DCTCP: frames may be marked, and the window shrinks by half the share marked.
    /// the gain is 1 in 2 to this power: 4 in the paper
    pub dctcp: Option<u32>,
    /// class of every frame at ports
    pub class: u8,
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

/// timer of a sender: flow `flow` may have waited long enough
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct Patience {
    flow: u32,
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
        /// the window after, in bytes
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
    /// per sender and flow: the first byte missing, and the segments beyond it by first byte
    receiving: BTreeMap<(Address, u32), (u64, BTreeMap<u64, u32>)>,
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
    /// acknowledgements of `base` in a row
    repeats: u32,
    /// repairing a loss: `next` when it was found
    recovering: Option<u64>,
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

const ONE: u64 = 1 << 20;
/// RFC 6298 lets patience stop growing at a minute
const LONGEST: Duration = Duration::from_s(60);

impl Config {
    /// 1,500 byte frames, an initial window of 2 segments
    pub fn new(patience: Duration, dctcp: Option<u32>) -> Config {
        Config {
            segment: 1_460,
            header: 40,
            window: 2,
            patience,
            dctcp,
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
}

impl Sender {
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
            nic.wake(deadline - nic.now(), Patience { flow });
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
    fn marked(&mut self, config: &Config, bytes: u64, marked: bool, gain: u32, nic: &mut Nic<Tcp>) {
        let marks = &mut self.marks;
        marks.seen.0 += bytes;
        marks.seen.1 += if marked { bytes } else { 0 };
        if self.base > marks.until {
            let share = marks.seen.1 * ONE / marks.seen.0;
            marks.share = marks.share - (marks.share >> gain) + (share >> gain);
            (marks.seen, marks.until) = ((0, 0), self.top);
        }
        if marked && self.base > marks.cut_until && self.recovering.is_none() {
            marks.cut_until = self.top;
            let less = self.window - (self.window * marks.share / ONE) / 2;
            self.window = less.max(u64::from(config.segment));
            self.threshold = self.window;
            let (flow, cause, window) = (self.flow.id, Cause::Marks, self.window);
            nic.record(|| Event::Cut {
                flow,
                cause,
                window,
            });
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
            match self.recovering {
                // the loss is repaired
                Some(found) if through >= found => {
                    self.window = self.threshold.min(self.top - self.base + segment);
                    (self.recovering, self.repeats) = (None, 0);
                }
                // one more segment was lost
                Some(_) => {
                    self.window = self.window.saturating_sub(bytes) + segment;
                    self.repeat(config, nic);
                }
                None => {
                    self.repeats = 0;
                    self.window += match self.window < self.threshold {
                        true => bytes.min(segment),
                        false => (segment * segment / self.window).max(1),
                    };
                }
            }
            if let Some(gain) = config.dctcp {
                self.marked(config, bytes, marked, gain, nic);
            }
        } else if through == self.base && self.base < self.top {
            self.repeats += 1;
            if self.recovering.is_some() {
                self.window += segment;
            } else if self.repeats == 3 && self.base >= self.after {
                self.threshold = ((self.top - self.base) / 2).max(2 * segment);
                self.window = self.threshold + 3 * segment;
                (self.recovering, self.after) = (Some(self.top), self.top);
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
            (self.recovering, self.repeats, self.after) = (None, 0, self.top);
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
    type Wake = Patience;
    type Start = Flow;
    type Record = Event;

    fn start(&mut self, flow: Flow, nic: &mut Nic<Tcp>) {
        let mut sender = Sender {
            flow,
            began: nic.now(),
            base: 0,
            next: 0,
            top: 0,
            window: u64::from(self.config.window) * u64::from(self.config.segment),
            threshold: u64::MAX,
            repeats: 0,
            recovering: None,
            after: 0,
            trip: None,
            patience: self.config.patience,
            deadline: None,
            timer: None,
            marks: Marks::default(),
            again: 0,
            waits: 0,
        };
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
                let (through, beyond) = self.receiving.entry((frame.from, flow)).or_default();
                if from > *through {
                    beyond.insert(from, length);
                } else if from + u64::from(length) > *through {
                    *through = from + u64::from(length);
                    while let Some((first, length)) = beyond.pop_first() {
                        if first > *through {
                            beyond.insert(first, length);
                            break;
                        }
                        *through = (*through).max(first + u64::from(length));
                    }
                }
                let marked = frame.ecn == Ecn::Congested;
                let through = *through;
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

    fn wake(&mut self, Patience { flow }: Patience, nic: &mut Nic<Tcp>) {
        if let Some(sender) = self.sending.get_mut(&flow) {
            sender.waited(&self.config, nic);
        }
    }
}
