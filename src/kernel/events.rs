//! the events to come. `Sequential` has them in one queue. `Parallel` has them by node:
//! each node's messages in the order they were sent to it, with a key for each that is
//! sorted when the node is visited

use super::calendar::Calendar;
use super::error::Rule;
use super::inputs::Edge;
use super::node::{OutEdge, rank};
use super::time::{Duration, Time};
use std::cmp::Ordering;
use std::collections::BinaryHeap;
use std::sync::Arc;

#[derive(Clone)]
pub(super) enum Events<M, T> {
    Queue(Queue<M, T>),
    Cells(Cells<M, T>),
}

/// a message on its way: where it goes, from which source, when it is there
#[derive(Clone, Copy)]
pub(super) struct Arrival {
    pub(super) thread: u32,
    pub(super) place: u32,
    pub(super) rank: u32,
    pub(super) time: u64,
}

impl<M, T> Events<M, T> {
    #[inline(always)]
    pub(super) fn message(&mut self, arrival: Arrival, message: M) {
        match self {
            Events::Queue(queue) => {
                let Arrival {
                    place, rank, time, ..
                } = arrival;
                queue.push(time, place, rank, Source::Message(message));
            }
            Events::Cells(cells) if arrival.thread == cells.thread => {
                cells.message(&arrival, message);
            }
            Events::Cells(cells) => cells.away[arrival.thread as usize].push((arrival, message)),
        }
    }

    #[inline(always)]
    pub(super) fn timer(&mut self, time: u64, place: u32, timer: T) {
        match self {
            Events::Queue(queue) => queue.push(time, place, rank::TIMER, Source::Timer(timer)),
            Events::Cells(cells) => cells.timer(time, place, timer),
        }
    }
}

/// the edges of the nodes of one thread
#[derive(Clone)]
pub(super) struct Edges {
    /// per node: its thread, and its place there
    home: Arc<[(u32, u32)]>,
    /// edges of the node at place `p`: `edges[first[p]..first[p + 1]]`
    first: Vec<u32>,
    edges: Vec<EdgeState>,
}

#[derive(Clone, Copy)]
struct EdgeState {
    minimum: u64,
    /// arrival of the last message
    last: u64,
    /// the first node it leads to, how many there are, and its rank at each
    to: u32,
    count: u32,
    rank: u32,
}

impl Edges {
    pub(super) fn new(home: Arc<[(u32, u32)]>) -> Edges {
        Edges {
            home,
            first: vec![0],
            edges: Vec::new(),
        }
    }

    /// the node of the next place, with its edges
    pub(super) fn node(&mut self, edges: &[Edge]) {
        self.edges.extend(edges.iter().map(|edge| EdgeState {
            minimum: edge.minimum,
            last: 0,
            to: edge.to,
            count: edge.count,
            rank: edge.rank,
        }));
        self.first.push(self.edges.len() as u32);
    }

    /// checks a message of the node at `place` to node `member` of an edge
    #[inline(always)]
    pub(super) fn send(
        &mut self,
        (place, now): (u32, u64),
        (number, member): (OutEdge, u32),
        delay: Duration,
    ) -> Result<Arrival, Rule> {
        let time = now.checked_add(delay.as_ps()).ok_or(Rule::TimeOverflow)?;
        let (first, end) = (self.first[place as usize], self.first[place as usize + 1]);
        if number.0 >= end - first {
            return Err(Rule::NoSuchEdge(number));
        }
        let edge = &mut self.edges[(first + number.0) as usize];
        if member >= edge.count {
            return Err(Rule::NoSuchMember {
                edge: number,
                member,
            });
        }
        if delay.as_ps() < edge.minimum {
            let minimum = Duration::from_ps(edge.minimum);
            return Err(Rule::ShortDelay {
                edge: number,
                delay,
                minimum,
            });
        }
        if time < edge.last {
            let (arrival, last) = (Time::from_ps(time), Time::from_ps(edge.last));
            return Err(Rule::OutOfOrder {
                edge: number,
                arrival,
                last,
            });
        }
        edge.last = time;
        let (thread, place) = self.home[(edge.to + member) as usize];
        Ok(Arrival {
            thread,
            place,
            rank: edge.rank,
            time,
        })
    }
}

#[derive(Clone)]
pub(super) enum Source<M, T> {
    Message(M),
    Timer(T),
}

/// all events to come, least first
#[derive(Clone)]
pub(super) struct Queue<M, T> {
    pending: BinaryHeap<Pending<M, T>>,
    pushed: u64,
}

#[derive(Clone)]
pub(super) struct Pending<M, T> {
    pub(super) time: u64,
    pub(super) place: u32,
    pub(super) rank: u32,
    /// in the order pushed, which for one source is the order sent
    order: u64,
    pub(super) source: Source<M, T>,
}

impl<M, T> Queue<M, T> {
    pub(super) fn new() -> Queue<M, T> {
        Queue {
            pending: BinaryHeap::new(),
            pushed: 0,
        }
    }

    fn push(&mut self, time: u64, place: u32, rank: u32, source: Source<M, T>) {
        self.pushed += 1;
        self.pending.push(Pending {
            time,
            place,
            rank,
            order: self.pushed,
            source,
        });
    }

    /// time and node of the least
    pub(super) fn peek(&self) -> Option<(u64, u32)> {
        self.pending.peek().map(|event| (event.time, event.place))
    }

    pub(super) fn pop(&mut self) -> Option<Pending<M, T>> {
        self.pending.pop()
    }
}

impl<M, T> Pending<M, T> {
    fn key(&self) -> (u64, u32, u32, u64) {
        (self.time, self.place, self.rank, self.order)
    }
}

// the greatest leaves a `BinaryHeap` first
impl<M, T> Ord for Pending<M, T> {
    fn cmp(&self, other: &Pending<M, T>) -> Ordering {
        other.key().cmp(&self.key())
    }
}

impl<M, T> PartialOrd for Pending<M, T> {
    fn partial_cmp(&self, other: &Pending<M, T>) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl<M, T> PartialEq for Pending<M, T> {
    fn eq(&self, other: &Pending<M, T>) -> bool {
        self.key() == other.key()
    }
}

impl<M, T> Eq for Pending<M, T> {}

/// time of a message, then its rank and its place among the messages of its node: the order
/// in which the node gets them
pub(super) type Key = (u64, u64);

/// what one node has to come
#[derive(Clone)]
struct Cell<M, T> {
    /// minimum time of an event to come
    next: Option<u64>,
    /// the pass the calendar has the node for. an event from `from` on is in time for it
    pass: u64,
    from: u64,
    /// in the order they were sent to it. none in place of one delivered in this visit
    messages: Vec<(u64, u32, Option<M>)>,
    /// the first to go off is kept here: most nodes have one, and a heap is a cache miss
    timer: Option<Set<T>>,
    later: BinaryHeap<Set<T>>,
    timers_set: u64,
}

#[derive(Clone)]
struct Set<T> {
    time: u64,
    order: u64,
    timer: T,
}

impl<T> Ord for Set<T> {
    fn cmp(&self, other: &Set<T>) -> Ordering {
        (other.time, other.order).cmp(&(self.time, self.order))
    }
}

impl<T> PartialOrd for Set<T> {
    fn partial_cmp(&self, other: &Set<T>) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl<T> PartialEq for Set<T> {
    fn eq(&self, other: &Set<T>) -> bool {
        self.cmp(other) == Ordering::Equal
    }
}

impl<T> Eq for Set<T> {}

/// what the nodes of one thread have to come, by place
#[derive(Clone)]
pub(super) struct Cells<M, T> {
    thread: u32,
    cells: Vec<Cell<M, T>>,
    pub(super) calendar: Calendar,
    /// per thread: messages to its nodes
    pub(super) away: Vec<Vec<(Arrival, M)>>,
}

/// no pass
const NEVER: u64 = u64::MAX;

impl<M, T> Cells<M, T> {
    pub(super) fn new(
        thread: u32,
        threads: usize,
        nodes: usize,
        calendar: Calendar,
    ) -> Cells<M, T> {
        let cell = || Cell {
            next: None,
            pass: NEVER,
            from: u64::MAX,
            messages: Vec::new(),
            timer: None,
            later: BinaryHeap::new(),
            timers_set: 0,
        };
        Cells {
            thread,
            cells: (0..nodes).map(|_| cell()).collect(),
            calendar,
            away: (0..threads).map(|_| Vec::new()).collect(),
        }
    }

    /// takes in a message to a node of this thread
    #[inline(always)]
    pub(super) fn message(&mut self, arrival: &Arrival, message: M) {
        let Arrival {
            place, rank, time, ..
        } = *arrival;
        let cell = &mut self.cells[place as usize];
        cell.messages.push((time, rank, Some(message)));
        if cell.next.is_none_or(|next| time < next) {
            cell.next = Some(time);
            if time < cell.from {
                self.list(place, time);
            }
        }
    }

    #[inline(always)]
    fn timer(&mut self, time: u64, place: u32, timer: T) {
        let cell = &mut self.cells[place as usize];
        cell.timers_set += 1;
        let order = cell.timers_set;
        let set = Set { time, order, timer };
        match &mut cell.timer {
            None => cell.timer = Some(set),
            Some(first) if time < first.time => cell.later.push(std::mem::replace(first, set)),
            Some(_) => cell.later.push(set),
        }
    }

    /// has the calendar visit the node in the first pass that covers `time`
    fn list(&mut self, place: u32, time: u64) {
        let cell = &mut self.cells[place as usize];
        let (pass, from) = self.calendar.pass_of(place, time);
        if pass < cell.pass {
            (cell.pass, cell.from) = (pass, from);
            self.calendar.add(place, pass);
        }
    }

    /// whether the calendar's entry of the node for `pass` still stands
    pub(super) fn is_listed(&self, place: u32, pass: u64) -> bool {
        self.cells[place as usize].pass == pass
    }

    /// begins a visit: the keys of the messages up to `limit` go to `batch`, in order
    pub(super) fn open(&mut self, place: u32, limit: u64, batch: &mut Vec<Key>) {
        let cell = &mut self.cells[place as usize];
        batch.clear();
        let mut next = None::<u64>;
        for (at, (time, rank, _)) in (0..).zip(&cell.messages) {
            if *time > limit {
                next = Some(next.map_or(*time, |next| next.min(*time)));
            } else {
                batch.push((*time, u64::from(*rank) << 32 | at));
            }
        }
        batch.sort_unstable();
        // no entry in the calendar during the visit: `close` makes one
        (cell.next, cell.from) = (next, 0);
    }

    /// ends a visit. `input`: time of the next input event
    pub(super) fn close(&mut self, place: u32, input: Option<u64>) {
        let cell = &mut self.cells[place as usize];
        cell.messages.retain(|(.., message)| message.is_some());
        let timer = cell.timer.as_ref().map(|set| set.time);
        cell.next = [cell.next, timer, input].into_iter().flatten().min();
        (cell.pass, cell.from) = (NEVER, u64::MAX);
        if let Some(next) = cell.next {
            self.list(place, next);
        }
    }

    /// starts the calendar anew at `base`, before which nothing is to come
    pub(super) fn restart(&mut self, base: u64) {
        self.calendar.restart(base);
        for place in 0..self.cells.len() as u32 {
            let cell = &mut self.cells[place as usize];
            (cell.pass, cell.from) = (NEVER, u64::MAX);
            if let Some(next) = cell.next {
                self.list(place, next);
            }
        }
    }

    /// the node has an input event at `time`. between runs
    pub(super) fn expect(&mut self, place: u32, time: u64) {
        let next = &mut self.cells[place as usize].next;
        *next = Some(next.map_or(time, |next| next.min(time)));
    }

    /// the node gets nothing more
    pub(super) fn silence(&mut self, place: u32) {
        let cell = &mut self.cells[place as usize];
        cell.messages.clear();
        cell.timer = None;
        cell.later.clear();
        cell.next = None;
    }

    pub(super) fn least(&self) -> Option<u64> {
        self.cells.iter().filter_map(|cell| cell.next).min()
    }

    #[inline(always)]
    pub(super) fn next_timer(&self, place: u32) -> Option<u64> {
        let first = self.cells[place as usize].timer.as_ref();
        first.map(|set| set.time)
    }

    #[inline(always)]
    pub(super) fn pop_timer(&mut self, place: u32) -> Option<T> {
        let cell = &mut self.cells[place as usize];
        let first = cell.timer.take();
        if !cell.later.is_empty() {
            cell.timer = cell.later.pop();
        }
        first.map(|set| set.timer)
    }

    /// the message of a key. alone: with its rank beside it, it was copied twice, by loads
    /// that cannot be served from the stores before them
    #[inline(always)]
    pub(super) fn take(&mut self, place: u32, (_, key): Key) -> Option<M> {
        let (.., message) = &mut self.cells[place as usize].messages[key as u32 as usize];
        message.take()
    }
}
