//! what a model implements, and all a handler can do

use super::bounds::END;
use super::error::Rule;
use super::events::{Edges, Events};
use super::time::{Duration, Time};
use std::hash::Hash;

/// in the order nodes were added
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Debug)]
pub struct NodeId(pub u32);

/// in the order the node's incoming edges were added
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Debug)]
pub struct InEdge(pub u32);

/// in the order the node's outgoing edges were added
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Debug)]
pub struct OutEdge(pub u32);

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
        from: InEdge,
        message: Self::Message,
        out: &mut OutboxOf<Self>,
    );

    fn timer(&mut self, now: Time, timer: Self::Timer, out: &mut OutboxOf<Self>);

    fn input(&mut self, now: Time, input: Self::Input, out: &mut OutboxOf<Self>);
}

pub type OutboxOf<N> = Outbox<<N as Node>::Message, <N as Node>::Timer, <N as Node>::Record>;

/// where the effects of a handler go. an effect that breaks a rule ends the run, and what
/// the handler does after it has no effect
pub struct Outbox<M, T, R> {
    pub(super) edges: Edges,
    pub(super) events: Events<M, T>,
    pub(super) records: Vec<(u64, NodeId, R)>,
    pub(super) recording: bool,
    pub(super) broken: Option<Rule>,
    /// the event being handled: its time, its node, and the node's place among its thread's
    now: u64,
    id: NodeId,
    place: u32,
}

impl<M, T, R> Outbox<M, T, R> {
    pub(super) fn new(edges: Edges, events: Events<M, T>) -> Outbox<M, T, R> {
        Outbox {
            edges,
            events,
            records: Vec::new(),
            recording: false,
            broken: None,
            now: 0,
            id: NodeId(0),
            place: 0,
        }
    }

    /// for a copy of a run, between two calls of `run`: no records wait
    pub(super) fn copy(&self) -> Outbox<M, T, R>
    where
        M: Clone,
        T: Clone,
    {
        Outbox {
            broken: self.broken,
            ..Outbox::new(self.edges.clone(), self.events.clone())
        }
    }

    #[inline(always)]
    pub(super) fn begin(&mut self, now: u64, id: NodeId, place: u32) {
        (self.now, self.id, self.place) = (now, id, place);
    }

    /// `delay` at least the edge's minimum, arrival no earlier than the edge's last
    #[inline(always)]
    pub fn send(&mut self, edge: OutEdge, delay: Duration, message: M) {
        self.send_to(edge, 0, delay, message);
    }

    /// to node `member` of those the edge leads to
    #[inline(always)]
    pub fn send_to(&mut self, edge: OutEdge, member: u32, delay: Duration, message: M) {
        match (self.edges).send((self.place, self.now), (edge, member), delay) {
            Ok(_) if self.broken.is_some() => {}
            Ok(arrival) => self.events.message(arrival, message),
            Err(rule) => self.broken = self.broken.or(Some(rule)),
        }
    }

    /// `delay` at least 1 ps. cannot be cancelled
    #[inline(always)]
    pub fn timer(&mut self, delay: Duration, timer: T) {
        match self.now.saturating_add(delay.as_ps()) {
            _ if self.broken.is_some() => {}
            _ if delay == Duration::ZERO => self.broken = Some(Rule::ZeroTimer),
            END.. => self.broken = Some(Rule::TimeOverflow),
            time => self.events.timer(time, self.place, timer),
        }
    }

    /// `record` runs only if the run keeps a trace
    #[inline(always)]
    pub fn record(&mut self, record: impl Fn() -> R) {
        if self.recording {
            self.records.push((self.now, self.id, record()));
        }
    }
}
