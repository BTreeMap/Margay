//! what a model implements, and all a node can do

use super::bounds::END;
use super::cells::{Cells, Queue};
use super::edges::{Edges, To};
use super::error::Rule;
use super::inbox::{Delivery, Inbox};
use super::store::{Slot, Store};
use super::time::Time;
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

/// unit of state. a run visits it whenever something is due at it, and it then does all that
/// is due, in order of time. what it does must not depend on where the visits end: two that
/// follow each other do what one does that goes as far. nor on anything but `self` and what
/// the visit gives. `Events` is a node that keeps to this
pub trait Node {
    /// what crosses an edge. the kernel never reads it, the checksum hashes it
    type Message: Copy + Hash;
    /// the part of a message that stays in one place while it moves from node to node
    type Body: Hash;
    /// what a run is given before it starts, or between two calls of `run`
    type Input: Hash;
    /// entry of the trace
    type Record;

    /// does all that is due up to and including `inbox.until()`. returns when the node next has
    /// something to do if nothing comes in, a later time, and `Time::MAX` for never
    fn visit(&mut self, inbox: &mut InboxOf<Self>, out: &mut OutboxOf<Self>) -> Time;
}

pub type InboxOf<'a, N> = Inbox<'a, <N as Node>::Message, <N as Node>::Input>;
pub type OutboxOf<N> = Outbox<<N as Node>::Message, <N as Node>::Body, <N as Node>::Record>;

/// where the effects of a visit go. an effect that breaks a rule ends the run, and what the
/// node does after it has no effect
pub struct Outbox<M, B, R> {
    pub bodies: Store<B>,
    /// no message that leaves before this is one of the visit. `u64::MAX` once a rule is broken
    from: u64,
    pub(super) edges: Edges,
    /// messages to the nodes of this thread, and all others
    pub(super) cells: Cells<M>,
    pub(super) away: Away<M, B>,
    pub(super) records: Vec<Entry<R>>,
    pub(super) recording: bool,
    pub(super) broken: Option<(u64, Rule)>,
    /// time of the last event, and how many there were
    pub(super) last: u64,
    pub(super) events: u64,
    /// the node being visited, and the first time that it has not run to before
    id: NodeId,
    began: u64,
}

/// with its time, its node, and its lane there
pub(super) type Entry<R> = (u64, NodeId, u32, R);

#[derive(Clone)]
pub(super) enum Away<M, B> {
    /// `Sequential` has all in one queue, and no cells
    Queue(Queue<M>),
    /// per thread: messages to its nodes, with their places and bodies
    Threads(Vec<Vec<Mail<M, B>>>),
}

pub(super) type Mail<M, B> = (u32, Delivery<M>, Option<B>);

impl<M: Copy, B, R> Outbox<M, B, R> {
    pub(super) fn new(edges: Edges, cells: Cells<M>, away: Away<M, B>) -> Outbox<M, B, R> {
        Outbox {
            bodies: Store::default(),
            edges,
            cells,
            away,
            records: Vec::new(),
            recording: false,
            broken: None,
            last: 0,
            events: 0,
            id: NodeId(0),
            began: 0,
            from: 0,
        }
    }

    #[inline(always)]
    pub(super) fn begin(&mut self, from: u64, id: NodeId, own: (u32, u32)) {
        self.edges.begin(own);
        (self.from, self.began, self.id) = (from, from, id);
    }

    /// `message` leaves at `now`, a time of this visit, and arrives at `arrival`: no sooner than
    /// the edge's minimum allows, and no earlier than the last over this edge
    #[inline(always)]
    pub fn send(
        &mut self,
        (now, arrival): (Time, Time),
        edge: OutEdge,
        message: &M,
        body: Option<Slot>,
    ) {
        let times = (now.as_ps(), arrival.as_ps());
        if times.0 < self.from {
            return self.refuse(times, edge);
        }
        let to = match self.edges.send(edge, times) {
            Ok(to) => to,
            Err(rule) => return self.breaks(times.0, rule),
        };
        let item = || Delivery {
            time: arrival,
            from: InEdge(to.rank),
            body,
            message: *message,
        };
        if to.thread != self.cells.thread {
            return self.leave(to, item());
        }
        // made where it stays, and not copied there
        match self.cells.near(to.place, times.1) {
            Some(items) => items.push(item()),
            None => self.cells.put_off(to.place, item()),
        }
    }

    /// a message to a node of another thread, or of `Sequential`
    #[inline(never)]
    fn leave(&mut self, to: To, item: Delivery<M>) {
        match &mut self.away {
            Away::Queue(queue) => queue.push(to.place, item),
            Away::Threads(threads) => {
                let body = item.body.map(|slot| self.bodies.take(slot));
                threads[to.thread as usize].push((to.place, item, body));
            }
        }
    }

    /// the message is of a time before the visit, or a rule was broken before. it may break
    /// one at an earlier time
    #[cold]
    fn refuse(&mut self, (now, arrival): (u64, u64), edge: OutEdge) {
        let rule = match now < self.began {
            true => Some(Rule::Past(Time::from_ps(arrival))),
            false => self.edges.send(edge, (now, arrival)).err(),
        };
        if let Some(rule) = rule {
            self.breaks(now, rule);
        }
    }

    /// the node does something at `now` of its own: a timer has gone off, or the like. for
    /// `now()` and `events()` of the run, which count what comes in by themselves
    #[inline(always)]
    pub fn did(&mut self, now: Time) {
        self.came(now.as_ps(), 1);
    }

    #[inline(always)]
    pub(super) fn came(&mut self, last: u64, events: u64) {
        if self.broken.is_none() {
            self.last = self.last.max(last);
            self.events += events;
        }
    }

    /// for a copy of a run, between two calls of `run`: no records wait
    pub(super) fn copy(&self) -> Outbox<M, B, R>
    where
        B: Clone,
    {
        Outbox {
            bodies: self.bodies.clone(),
            broken: self.broken,
            last: self.last,
            events: self.events,
            ..Outbox::new(self.edges.clone(), self.cells.clone(), self.away.clone())
        }
    }

    /// the node breaks a rule at `now`. the first counts, by time
    #[cold]
    pub(super) fn breaks(&mut self, now: u64, rule: Rule) {
        if self.broken.is_none_or(|(before, _)| now < before) {
            self.broken = Some((now, rule));
        }
        self.from = u64::MAX;
    }

    /// whether a rule is broken, so that nothing the node does later counts any more
    pub fn is_over(&self) -> bool {
        self.broken.is_some()
    }

    /// a timer for `delay` after `now` must have one, and be before the end of time
    pub(super) fn may_wait(&mut self, now: u64, time: u64) -> bool {
        match time {
            END.. => self.breaks(now, Rule::TimeOverflow),
            _ if time == now => self.breaks(now, Rule::ZeroTimer),
            _ => return true,
        }
        false
    }

    /// `record` runs only if the run keeps a trace. records of one time are in the order of
    /// their lanes, and in one lane as written. a node that does what is due at one time in an
    /// order that depends on where its visits end has a lane for each part
    #[inline(always)]
    pub fn record(&mut self, now: Time, lane: u32, record: impl Fn() -> R) {
        if self.recording && self.broken.is_none() {
            self.records.push((now.as_ps(), self.id, lane, record()));
        }
    }
}
