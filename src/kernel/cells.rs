//! the messages to come. `Sequential` has them in one queue. `Parallel` has them by node and
//! pass: a visit takes all that a node has for its pass, and sorts keys for them

use super::bounds::{END, KEPT, NEAR, Now, Visit};
use super::calendar::Calendar;
use super::inbox::Delivery;
use super::wheel::Wheel;
use std::cmp::Ordering;
use std::collections::BinaryHeap;

/// the time of what is not to come: `Time::MAX`
pub(super) const NEVER: u64 = END;

/// the pass of a node that has nothing to do unless something comes
const NONE: u64 = u64::MAX;

/// what is to come to one node
#[derive(Clone)]
struct Cell<M> {
    /// `Visit::lag`
    lag: u64,
    /// for each pass, by its number modulo `KEPT`, in the order they were sent here
    items: [Vec<Delivery<M>>; KEPT as usize],
    /// when it has something to do though no message comes: an input, or what it has set
    next: u64,
    /// the pass that the calendar has the node for on that account
    listed: u64,
}

/// what the nodes of one thread have to come, by place
#[derive(Clone)]
pub(super) struct Cells<M> {
    pub(super) thread: u32,
    cells: Vec<Cell<M>>,
    pub(super) calendar: Calendar,
    /// the pass in progress
    now: Now,
    /// each for `KEPT - 1` passes before its own
    far: Wheel<(u32, Delivery<M>)>,
}

impl<M> Cells<M> {
    /// for `Sequential`: of no thread that an edge leads to
    pub(super) fn none() -> Cells<M> {
        Cells::new(u32::MAX, Calendar::new((1, 0), 1, Vec::new()))
    }

    pub(super) fn new(thread: u32, calendar: Calendar) -> Cells<M> {
        let cell = |visit: &Visit| Cell {
            lag: visit.lag,
            items: std::array::from_fn(|_| Vec::new()),
            next: NEVER,
            listed: NONE,
        };
        Cells {
            thread,
            cells: calendar.visits().iter().map(cell).collect(),
            now: calendar.bounds.now(0),
            calendar,
            far: Wheel::default(),
        }
    }
}

impl<M: Copy> Cells<M> {
    /// where to add a message to a node of this thread that arrives at `time`. none if it has to
    /// be `put_off`
    #[inline(always)]
    pub(super) fn near(&mut self, place: u32, time: u64) -> Option<&mut Vec<Delivery<M>>> {
        let cell = &mut self.cells[place as usize];
        let pass = self.calendar.bounds.pass_of(cell.lag, time);
        if pass - self.now.pass >= KEPT - 1 {
            return None;
        }
        let items = &mut cell.items[(pass % KEPT) as usize];
        if items.is_empty() {
            self.calendar.add(place, pass);
        }
        Some(items)
    }

    pub(super) fn push(&mut self, place: u32, item: Delivery<M>) {
        match self.near(place, item.time.as_ps()) {
            Some(items) => items.push(item),
            None => self.put_off(place, item),
        }
    }

    #[inline(never)]
    pub(super) fn put_off(&mut self, place: u32, item: Delivery<M>) {
        let lag = self.cells[place as usize].lag;
        let pass = self.calendar.bounds.pass_of(lag, item.time.as_ps());
        self.far.put(pass - (KEPT - 2), (place, item));
    }

    /// goes on to `pass`. there is nothing to do in the passes before it
    pub(super) fn turn(&mut self, pass: u64) {
        self.calendar.turn(pass);
        self.now = self.calendar.bounds.now(pass);
        // before this pass sends anything: of two messages that arrive over one edge at one
        // time, the one sent first is in the cell first
        if !self.far.skips(pass) {
            let mut far = std::mem::take(&mut self.far);
            far.take(pass, |_, (place, item)| self.push(place, item));
            self.far = far;
        }
    }

    /// the first pass from `pass` on that has something to do
    pub(super) fn soonest(&self, pass: u64) -> Option<u64> {
        let far = self.far.soonest().map(|first| (first + KEPT - 2).max(pass));
        self.calendar.soonest(pass).into_iter().chain(far).min()
    }

    /// has the calendar visit the node in the pass that covers `time`, if it has it for no
    /// earlier one on its own account
    #[inline(always)]
    fn list(&mut self, place: u32, time: u64) {
        let cell = &mut self.cells[place as usize];
        let pass = self.calendar.bounds.pass_of(cell.lag, time);
        if pass < cell.listed {
            cell.listed = pass;
            self.calendar.add(place, pass);
        }
    }

    /// the first and the last time of the pass in progress at `place`
    #[inline(always)]
    pub(super) fn window(&self, place: u32) -> (u64, u64) {
        let base = self.calendar.bounds.base;
        self.now.window(base, self.cells[place as usize].lag)
    }

    /// begins the visit of a node: its messages for the pass in progress, but not those after
    /// `limit`, where the run ends within the pass
    #[inline(always)]
    pub(super) fn open(&mut self, place: u32, limit: u64, cut: bool) -> Vec<Delivery<M>> {
        let cell = &mut self.cells[place as usize];
        if cell.listed <= self.now.pass {
            cell.listed = NONE;
        }
        let kept = &mut cell.items[(self.now.pass % KEPT) as usize];
        let mut items = std::mem::take(kept);
        if cut {
            kept.extend(items.extract_if(.., |item| item.time.as_ps() > limit));
        }
        items
    }

    /// ends it. `next`: when the node has something to do if no message comes. `items`: from
    /// `open`, for its memory
    #[inline(always)]
    pub(super) fn close(&mut self, place: u32, next: u64, mut items: Vec<Delivery<M>>) {
        let cell = &mut self.cells[place as usize];
        let kept = &mut cell.items[(self.now.pass % KEPT) as usize];
        if kept.is_empty() {
            items.clear();
            *kept = items;
        }
        cell.next = next;
        if next < NEVER {
            self.list(place, next);
        }
    }

    /// starts the calendar anew at `base`, before which nothing is to come
    pub(super) fn restart(&mut self, base: u64) {
        self.calendar.restart(base);
        self.now = self.calendar.bounds.now(0);
        // messages of one pass may now be of several, and the other way round. those over one
        // edge go back as they were sent: in order of time, and stable
        let mut far: Vec<_> = std::mem::take(&mut self.far).into_entries().collect();
        far.sort_by_key(|(_, item)| item.time);
        let mut near = Vec::new();
        for place in 0..self.cells.len() as u32 {
            let cell = &mut self.cells[place as usize];
            cell.listed = NONE;
            cell.items.iter_mut().for_each(|items| near.append(items));
            near.sort_by_key(|item: &Delivery<M>| item.time);
            near.drain(..).for_each(|item| self.push(place, item));
            let next = self.cells[place as usize].next;
            if next < NEVER {
                self.list(place, next);
            }
        }
        for (place, item) in far {
            self.push(place, item);
        }
    }

    /// the node has an input at `time`. between runs
    pub(super) fn expect(&mut self, place: u32, time: u64) {
        let next = &mut self.cells[place as usize].next;
        *next = time.min(*next);
    }

    /// the node gets nothing more
    pub(super) fn silence(&mut self, place: u32) {
        let cell = &mut self.cells[place as usize];
        cell.items.iter_mut().for_each(Vec::clear);
        cell.next = NEVER;
    }

    /// the least time of anything to come
    pub(super) fn least(&self) -> Option<u64> {
        let near = self.cells.iter().flat_map(|cell| {
            let items = cell.items.iter().flatten().map(|item| item.time.as_ps());
            items.chain([cell.next])
        });
        let far = self.far.iter().map(|(_, item)| item.time.as_ps());
        near.chain(far).min().filter(|time| *time < NEVER)
    }
}

const _: () = assert!(KEPT <= NEAR && KEPT.is_power_of_two());

/// all that is to come, least first: messages, and nodes that have something to do
#[derive(Clone)]
pub(super) struct Queue<M> {
    pending: BinaryHeap<Waiting<M>>,
    pushed: u64,
}

#[derive(Clone)]
struct Waiting<M> {
    time: u64,
    node: u32,
    /// in the order pushed, which for one edge is the order sent
    order: u64,
    item: Option<Delivery<M>>,
}

impl<M: Copy> Queue<M> {
    pub(super) fn new() -> Queue<M> {
        Queue {
            pending: BinaryHeap::new(),
            pushed: 0,
        }
    }

    fn add(&mut self, time: u64, node: u32, item: Option<Delivery<M>>) {
        self.pushed += 1;
        self.pending.push(Waiting {
            time,
            node,
            order: self.pushed,
            item,
        });
    }

    pub(super) fn push(&mut self, node: u32, item: Delivery<M>) {
        self.add(item.time.as_ps(), node, Some(item));
    }

    /// the node has something to do at `time`
    pub(super) fn wake(&mut self, node: u32, time: u64) {
        self.add(time, node, None);
    }

    /// time and node of the least
    pub(super) fn peek(&self) -> Option<(u64, u32)> {
        self.pending.peek().map(|least| (least.time, least.node))
    }

    /// drops what is no longer so from the front. `next`: by node, when it has something to do
    pub(super) fn forget(&mut self, next: &[u64]) {
        while let Some(least) = self.pending.peek()
            && least.item.is_none()
            && next[least.node as usize] != least.time
        {
            self.pending.pop();
        }
    }

    /// takes the messages to `node` at `time`, in the order it gets them
    pub(super) fn take(&mut self, time: u64, node: u32) -> Vec<Delivery<M>> {
        let mut items = Vec::new();
        while self.peek() == Some((time, node)) {
            items.extend(self.pending.pop().and_then(|least| least.item));
        }
        // stable: over one edge as they were sent
        items.sort_by_key(|item| item.from);
        items
    }
}

impl<M> Waiting<M> {
    fn key(&self) -> (u64, u32, u64) {
        (self.time, self.node, self.order)
    }
}

// the greatest leaves a `BinaryHeap` first
impl<M> Ord for Waiting<M> {
    fn cmp(&self, other: &Waiting<M>) -> Ordering {
        other.key().cmp(&self.key())
    }
}

impl<M> PartialOrd for Waiting<M> {
    fn partial_cmp(&self, other: &Waiting<M>) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl<M> PartialEq for Waiting<M> {
    fn eq(&self, other: &Waiting<M>) -> bool {
        self.key() == other.key()
    }
}

impl<M> Eq for Waiting<M> {}
