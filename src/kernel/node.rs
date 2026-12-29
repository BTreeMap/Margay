//! what a model implements, and all a node can do

use super::bounds::END;
use super::cells::{Cells, Queue};
use super::edges::Edges;
use super::error::Rule;
use super::inbox::{Delivery, Inbox, Item};
use super::store::{Slot, Store};
use super::time::Time;
use std::hash::Hash;

/// in the order nodes were added
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Debug)]
pub struct NodeId(pub u32);

/// of a node, which `Inputs::divide` can give several. what changes in one must not matter to
/// another
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Debug)]
pub struct Part {
    pub node: NodeId,
    pub number: u32,
}

/// the first part, for most nodes the only one
impl From<NodeId> for Part {
    fn from(node: NodeId) -> Part {
        Part { node, number: 0 }
    }
}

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
    type Input: Hash + Clone;
    /// entry of the trace
    type Record;

    /// does all that is due at one part (`inbox.part()`) up to and including `inbox.until()`.
    /// returns when it next has something to do if nothing comes in, a later time, and
    /// `Time::MAX` for never
    fn visit(&mut self, inbox: &mut InboxOf<Self>, out: &mut OutboxOf<Self>) -> Time;

    /// the part that an input is for. with none each part gets a copy, which is an event
    fn part(&self, _input: &Self::Input) -> Option<u32> {
        Some(0)
    }
}

pub type InboxOf<'a, N> = Inbox<'a, <N as Node>::Message, <N as Node>::Input>;
pub type OutboxOf<N> = Outbox<<N as Node>::Message, <N as Node>::Body, <N as Node>::Record>;

/// where the effects of a visit go. an effect that breaks a rule ends the run, and what the
/// node does after it has no effect
pub struct Outbox<M, B, R> {
    pub bodies: Store<B>,
    /// no message that leaves before this is one of the visit. `u64::MAX` once a rule is broken
    pub(super) from: u64,
    pub(super) edges: Edges,
    /// what is to come, of `Parallel`, and of `Sequential`
    pub(super) cells: Cells<M, B>,
    pub(super) queue: Option<Queue<M>>,
    pub(super) records: Vec<Entry<R>>,
    pub(super) recording: bool,
    pub(super) broken: Option<(u64, Rule)>,
    /// time of the last event, and how many there were
    pub(super) last: u64,
    pub(super) events: u64,
    /// what is being visited, and the first time that it has not run to before
    pub(super) at: At,
    began: u64,
}

/// what an executor knows of a part
#[derive(Clone, Copy)]
pub(super) struct At {
    pub(super) part: Part,
    /// its place among those of its thread, and that of the next part of the node, if any
    pub(super) place: u32,
    pub(super) next: Option<u32>,
    /// where the edges of its node begin (`Edges::node`)
    pub(super) edges: u32,
}

/// with its time, its part, and its lane there
pub(super) type Entry<R> = (u64, Part, u32, R);

impl<M: Copy, B, R> Outbox<M, B, R> {
    pub(super) fn new(
        edges: Edges,
        cells: Cells<M, B>,
        queue: Option<Queue<M>>,
    ) -> Outbox<M, B, R> {
        Outbox {
            bodies: Store::default(),
            edges,
            cells,
            queue,
            records: Vec::new(),
            recording: false,
            broken: None,
            last: 0,
            events: 0,
            at: At {
                part: NodeId(0).into(),
                place: 0,
                next: None,
                edges: 0,
            },
            began: 0,
            from: 0,
        }
    }

    #[inline(always)]
    pub(super) fn begin(&mut self, from: u64, at: At) {
        (self.from, self.began, self.at) = (from, from, at);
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
        if self.allows(times.0)
            && let Some(edge) = self.edges.again(&self.at, edge, times)
            && let Some(list) = self.cells.list(edge.slot)
        {
            // made where it stays, and not copied there
            let delivery = Delivery {
                time: arrival,
                from: InEdge(edge.to.rank),
                body,
                message: *message,
            };
            list.push(Item::new(edge.base, &delivery));
            return;
        }
        self.send_first((now, arrival), edge, message, body);
    }

    /// whether what the node does at `now` counts
    #[inline(always)]
    pub(super) fn allows(&self, now: u64) -> bool {
        now >= self.from
    }

    /// a message that does not go where the last one over its edge went, or not at all
    #[inline(never)]
    pub(super) fn send_first(
        &mut self,
        (now, arrival): (Time, Time),
        edge: OutEdge,
        message: &M,
        body: Option<Slot>,
    ) {
        let times = (now.as_ps(), arrival.as_ps());
        if !self.allows(times.0) {
            return self.refuse(times, edge);
        }
        let edge = match self.edges.send(&self.at, edge, times) {
            Ok(edge) => edge,
            Err(rule) => return self.breaks(times.0, rule),
        };
        let to = edge.to;
        let item = Delivery {
            time: arrival,
            from: InEdge(to.rank),
            body,
            message: *message,
        };
        if let Some(queue) = &mut self.queue {
            return queue.push(to.place, item);
        }
        match self.cells.near(to.place, times.1) {
            Some(near) => {
                (edge.slot, edge.base, edge.until) = (near.slot, near.base, near.until);
                let list = self.cells.room(to.place, near.pass, near.slot);
                list.push(Item::new(near.base, &item));
            }
            None => self.cells.put_off(to.place, item),
        }
    }

    /// hands a message to the next part of the node, which gets it as if it had come there
    #[inline(never)]
    pub fn pass_on(&mut self, delivery: &Delivery<M>) {
        let now = delivery.time.as_ps();
        let Some(next) = self.at.next else {
            return self.breaks(now, Rule::NoNextPart);
        };
        if now < self.began {
            self.breaks(now, Rule::Past(delivery.time));
        }
        if now < self.from {
            return;
        }
        // it counts once
        self.events -= 1;
        match &mut self.queue {
            Some(queue) => queue.push(next, *delivery),
            None => self.cells.push(next, *delivery),
        }
    }

    /// the message is of a time before the visit, or a rule was broken before. it may break
    /// one at an earlier time
    #[cold]
    fn refuse(&mut self, (now, arrival): (u64, u64), edge: OutEdge) {
        let rule = match now < self.began {
            true => Some(Rule::Past(Time::from_ps(arrival))),
            false => (self.edges.send(&self.at, edge, (now, arrival))).err(),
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
            ..Outbox::new(self.edges.clone(), self.cells.clone(), self.queue.clone())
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
            self.records
                .push((now.as_ps(), self.at.part, lane, record()));
        }
    }
}
