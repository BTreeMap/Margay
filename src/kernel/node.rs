//! what a model implements, and all a handler can do

use super::time::{Duration, Time};
use std::hash::Hash;

/// position of a node, in the order nodes were added
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Debug)]
pub struct NodeId(pub u32);

/// incoming edge of a node, in the order its edges were added
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Debug)]
pub struct Incoming(pub u32);

/// outgoing edge of a node, in the order its edges were added
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Debug)]
pub struct Outgoing(pub u32);

/// where an event came from. same-time events at a node arrive in this order
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Debug)]
pub enum Source {
    /// given before the run
    Input,
    /// set by the node itself
    Timer,
    /// sent by the node at the other end
    Edge(Incoming),
}

impl Source {
    pub(super) const INPUT: u32 = 0;
    pub(super) const TIMER: u32 = 1;
    pub(super) const EDGES: u32 = 2;

    pub(super) fn of(rank: u32) -> Source {
        match rank {
            Source::INPUT => Source::Input,
            Source::TIMER => Source::Timer,
            edge => Source::Edge(Incoming(edge - Source::EDGES)),
        }
    }
}

/// unit of state. a run gives it one event at a time
pub trait Node {
    /// payload of every event. the kernel never reads it, the checksum hashes it
    type Message: Hash;
    /// entry of the trace
    type Record;

    /// must depend on `self` and the arguments alone
    fn handle(
        &mut self,
        now: Time,
        from: Source,
        message: Self::Message,
        out: &mut Outbox<Self::Message, Self::Record>,
    );
}

/// effects of one handler call, applied when it returns
pub struct Outbox<M, R> {
    pub(super) sent: Vec<(Option<Outgoing>, Duration, M)>,
    pub(super) records: Vec<R>,
    pub(super) recording: bool,
}

impl<M, R> Outbox<M, R> {
    pub(super) fn new() -> Outbox<M, R> {
        Outbox {
            sent: Vec::new(),
            records: Vec::new(),
            recording: false,
        }
    }

    /// `delay` at least the edge's minimum, arrival no earlier than the edge's last
    pub fn send(&mut self, edge: Outgoing, delay: Duration, message: M) {
        self.sent.push((Some(edge), delay, message));
    }

    /// event for this node, `delay` at least 1 ps. cannot be cancelled
    pub fn timer(&mut self, delay: Duration, message: M) {
        self.sent.push((None, delay, message));
    }

    /// `record` runs only if the run keeps a trace
    pub fn record(&mut self, record: impl Fn() -> R) {
        if self.recording {
            self.records.push(record());
        }
    }
}
