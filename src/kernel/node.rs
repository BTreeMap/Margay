//! what a model implements, and all a handler can do

use super::time::{Duration, Time};
use std::hash::Hash;

/// in the order nodes were added
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Debug)]
pub struct NodeId(pub u32);

/// in the order the node's incoming edges were added
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Debug)]
pub struct Incoming(pub u32);

/// in the order the node's outgoing edges were added
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Debug)]
pub struct Outgoing(pub u32);

/// rank of a source among a node's simultaneous events
pub(super) mod rank {
    pub const INPUT: u32 = 0;
    pub const TIMER: u32 = 1;
    /// incoming edge `e` has rank `EDGES + e`
    pub const EDGES: u32 = 2;
}

/// unit of state. a run gives it one event at a time. simultaneous events come in the
/// order: input events, timers, then messages by incoming edge. each handler must depend
/// on `self` and its arguments alone
pub trait Node {
    /// what crosses an edge. the kernel never reads it, the checksum hashes it
    type Message: Hash;
    /// what the node sets for itself
    type Timer: Hash;
    /// what a run is given before it starts
    type Input: Hash;
    /// entry of the trace
    type Record;

    fn message(
        &mut self,
        now: Time,
        from: Incoming,
        message: Self::Message,
        out: &mut OutboxOf<Self>,
    );

    fn timer(&mut self, now: Time, timer: Self::Timer, out: &mut OutboxOf<Self>);

    fn input(&mut self, now: Time, input: Self::Input, out: &mut OutboxOf<Self>);
}

pub type OutboxOf<N> = Outbox<<N as Node>::Message, <N as Node>::Timer, <N as Node>::Record>;

/// effects of one handler call, applied when it returns
pub struct Outbox<M, T, R> {
    pub(super) sent: Vec<(Outgoing, Duration, M)>,
    pub(super) timers: Vec<(Duration, T)>,
    pub(super) records: Vec<R>,
    pub(super) recording: bool,
}

impl<M, T, R> Outbox<M, T, R> {
    pub(super) fn new() -> Outbox<M, T, R> {
        Outbox {
            sent: Vec::new(),
            timers: Vec::new(),
            records: Vec::new(),
            recording: false,
        }
    }

    /// `delay` at least the edge's minimum, arrival no earlier than the edge's last
    pub fn send(&mut self, edge: Outgoing, delay: Duration, message: M) {
        self.sent.push((edge, delay, message));
    }

    /// `delay` at least 1 ps. cannot be cancelled
    pub fn timer(&mut self, delay: Duration, timer: T) {
        self.timers.push((delay, timer));
    }

    /// `record` runs only if the run keeps a trace
    pub fn record(&mut self, record: impl Fn() -> R) {
        if self.recording {
            self.records.push(record());
        }
    }
}
