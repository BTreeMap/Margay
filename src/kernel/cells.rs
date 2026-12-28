//! the messages to come. `Sequential` has them in one queue. `Parallel` has them by part and
//! pass: a visit takes all that a part has for its pass, and sorts keys for them

use super::bounds::{self, END, NEAR, Now};
use super::calendar::Calendar;
use super::inbox::Delivery;
use super::wheel::Wheel;
use std::cmp::Ordering;
use std::collections::BinaryHeap;

/// the time of what is not to come: `Time::MAX`
pub(super) const NEVER: u64 = END;

/// the pass of a part that has nothing to do unless something comes
const NONE: u64 = u64::MAX;

/// passes whose messages are with their part, the one in progress first: from the least to the
/// most, a power of 2. what is for later ones waits in a wheel. the end of a long link has
/// thousands under way
const LEAST: u64 = 8;
const MOST: u64 = NEAR;

/// bits of size of the least memory for messages
const SMALL: u32 = 2;

/// what is to come to one part of a node
#[derive(Clone)]
struct Cell<M> {
    /// `Visit::lag`
    lag: u64,
    /// when it has something to do though no message comes: an input, or what it has set
    next: u64,
    /// the pass that the calendar has the part for on that account
    listed: u64,
    /// for each pass kept, by its number modulo how many they are, in the order they were sent
    /// here. one that is empty has no memory
    items: Box<[Vec<Delivery<M>>]>,
    /// as many bits of size as its last messages took
    size: u32,
}

/// memory for messages, by bits of size. what a visit has just read is in the cache, and is
/// where the next ones are written
struct Free<M>([Vec<Vec<Delivery<M>>>; 32]);

impl<M> Free<M> {
    /// `items` is full: moves it to twice as much memory, or to `size` if it has none
    #[inline(never)]
    fn widen(&mut self, items: &mut Vec<Delivery<M>>, size: u32) {
        let size = items.capacity().checked_ilog2().map_or(size, |now| now + 1);
        let more = self.0[size as usize].pop();
        let mut more = more.unwrap_or_else(|| Vec::with_capacity(1 << size));
        if !items.is_empty() {
            more.append(items);
            self.give(std::mem::take(items));
        }
        *items = more;
    }

    #[inline(always)]
    fn give(&mut self, mut items: Vec<Delivery<M>>) {
        if let Some(size) = items.capacity().checked_ilog2() {
            items.clear();
            self.0[size as usize].push(items);
        }
    }
}

impl<M> Default for Free<M> {
    fn default() -> Free<M> {
        Free(std::array::from_fn(|_| Vec::new()))
    }
}

/// a copy of a run has memory of its own
impl<M> Clone for Free<M> {
    fn clone(&self) -> Free<M> {
        Free::default()
    }
}

/// its times, and its messages
pub(super) type Visit<M> = ((u64, u64), Vec<Delivery<M>>);

/// what the parts on one thread have to come, by place
#[derive(Clone)]
pub(super) struct Cells<M> {
    pub(super) thread: u32,
    cells: Vec<Cell<M>>,
    pub(super) calendar: Calendar,
    /// the pass in progress
    now: Now,
    free: Free<M>,
    /// each for the first pass in which its own is among those kept
    far: Wheel<(u32, Delivery<M>)>,
}

impl<M> Cells<M> {
    /// for `Sequential`: of no thread that an edge leads to
    pub(super) fn none() -> Cells<M> {
        Cells::new(u32::MAX, Calendar::new((1, 0), 1, Vec::new()), &[])
    }

    /// `ahead`: by place, how many passes after the one in progress most messages are for
    pub(super) fn new(thread: u32, calendar: Calendar, ahead: &[u64]) -> Cells<M> {
        let cell = |(visit, ahead): (&bounds::Visit, &u64)| {
            // one that takes long to send is for a later pass than others
            let kept = (*ahead).min(MOST).saturating_add(LEAST - 2);
            let kept = kept.next_power_of_two().clamp(LEAST, MOST);
            Cell {
                lag: visit.lag,
                next: NEVER,
                listed: NONE,
                items: (0..kept).map(|_| Vec::new()).collect(),
                size: SMALL,
            }
        };
        Cells {
            thread,
            cells: calendar.visits().iter().zip(ahead).map(cell).collect(),
            now: calendar.bounds.now(0),
            free: Free::default(),
            calendar,
            far: Wheel::default(),
        }
    }
}

impl<M: Copy> Cells<M> {
    /// the slot for a message to a part on this thread that arrives at `time`, and the time from
    /// which on it is another. none if the message has to be `put_off`
    #[inline(always)]
    pub(super) fn near(&mut self, place: u32, time: u64) -> Option<(u32, u64)> {
        let cell = &mut self.cells[place as usize];
        let bounds = self.calendar.bounds;
        let pass = bounds.pass_of(cell.lag, time);
        let last = cell.items.len() - 1;
        if pass - self.now.pass >= last as u64 {
            return None;
        }
        let slot = pass as usize & last;
        if cell.items[slot].is_empty() {
            self.calendar.add(place, pass);
        }
        let (_, until) = bounds.now(pass).window(bounds.base, cell.lag);
        Some((slot as u32, until + 1))
    }

    /// where a message for this slot of a part is written
    #[inline(always)]
    pub(super) fn room(&mut self, place: u32, slot: u32) -> &mut Vec<Delivery<M>> {
        let cell = &mut self.cells[place as usize];
        let items = &mut cell.items[slot as usize];
        if items.len() == items.capacity() {
            self.free.widen(items, cell.size);
        }
        items
    }

    pub(super) fn push(&mut self, place: u32, item: Delivery<M>) {
        match self.near(place, item.time.as_ps()) {
            Some((slot, _)) => self.room(place, slot).push(item),
            None => self.put_off(place, item),
        }
    }

    #[inline(never)]
    pub(super) fn put_off(&mut self, place: u32, item: Delivery<M>) {
        let cell = &self.cells[place as usize];
        let pass = self.calendar.bounds.pass_of(cell.lag, item.time.as_ps());
        self.far
            .put(pass + 2 - cell.items.len() as u64, (place, item));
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
        let far = self
            .far
            .soonest()
            .map(|first| (first + LEAST - 2).max(pass));
        self.calendar.soonest(pass).into_iter().chain(far).min()
    }

    /// begins the visit of a part: the first and the last time that it is for, and the messages
    /// of these. `until`: when the run ends, which may be within the pass, or before it for this
    /// part, and then there is no visit
    #[inline(always)]
    pub(super) fn open(&mut self, place: u32, until: u64) -> Option<Visit<M>> {
        let cell = &mut self.cells[place as usize];
        let (from, last) = self.now.window(self.calendar.bounds.base, cell.lag);
        if until < from {
            return None;
        }
        if cell.listed <= self.now.pass {
            cell.listed = NONE;
        }
        let kept = &mut cell.items[self.now.pass as usize & (cell.items.len() - 1)];
        let mut items = std::mem::take(kept);
        if until < last {
            kept.extend(items.extract_if(.., |item| item.time.as_ps() > until));
        }
        Some(((from, last.min(until)), items))
    }

    /// ends it. `next`: when the part has something to do if no message comes. `items`: from
    /// `open`, for its memory
    #[inline(always)]
    pub(super) fn close(&mut self, place: u32, next: u64, items: Vec<Delivery<M>>) {
        let cell = &mut self.cells[place as usize];
        if !items.is_empty() {
            cell.size = (items.len() as u32).next_power_of_two().ilog2().max(SMALL);
            self.free.give(items);
        }
        cell.next = next;
        if next < NEVER {
            let pass = self.calendar.bounds.pass_of(cell.lag, next);
            if pass < cell.listed {
                cell.listed = pass;
                self.calendar.add(place, pass);
            }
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
            near.extend(cell.items.iter_mut().flat_map(std::mem::take));
            near.sort_by_key(|item: &Delivery<M>| item.time);
            near.drain(..).for_each(|item| self.push(place, item));
            let next = self.cells[place as usize].next;
            self.close(place, next, Vec::new());
        }
        for (place, item) in far {
            self.push(place, item);
        }
    }

    /// the part has an input at `time`. between runs
    pub(super) fn expect(&mut self, place: u32, time: u64) {
        let next = &mut self.cells[place as usize].next;
        *next = time.min(*next);
    }

    /// the part gets nothing more
    pub(super) fn silence(&mut self, place: u32) {
        let cell = &mut self.cells[place as usize];
        cell.items.fill_with(Vec::new);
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

/// all that is to come, least first: messages, and parts that have something to do
#[derive(Clone)]
pub(super) struct Queue<M> {
    pending: BinaryHeap<Waiting<M>>,
    pushed: u64,
}

#[derive(Clone)]
struct Waiting<M> {
    time: u64,
    part: u32,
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

    fn add(&mut self, time: u64, part: u32, item: Option<Delivery<M>>) {
        self.pushed += 1;
        self.pending.push(Waiting {
            time,
            part,
            order: self.pushed,
            item,
        });
    }

    pub(super) fn push(&mut self, part: u32, item: Delivery<M>) {
        self.add(item.time.as_ps(), part, Some(item));
    }

    /// the part has something to do at `time`
    pub(super) fn wake(&mut self, part: u32, time: u64) {
        self.add(time, part, None);
    }

    /// time and part of the least
    pub(super) fn peek(&self) -> Option<(u64, u32)> {
        self.pending.peek().map(|least| (least.time, least.part))
    }

    /// drops what is no longer so from the front. `next`: by part, when it has something to do
    pub(super) fn forget(&mut self, next: &[u64]) {
        while let Some(least) = self.pending.peek()
            && least.item.is_none()
            && next[least.part as usize] != least.time
        {
            self.pending.pop();
        }
    }

    /// puts the messages to `part` at `time` in `items`, in the order it gets them
    pub(super) fn take(&mut self, time: u64, part: u32, items: &mut Vec<Delivery<M>>) {
        items.clear();
        while self.peek() == Some((time, part)) {
            items.extend(self.pending.pop().and_then(|least| least.item));
        }
        if items.len() > 1 {
            // stable: over one edge as they were sent
            items.sort_by_key(|item| item.from);
        }
    }
}

impl<M> Waiting<M> {
    fn key(&self) -> (u64, u32, u64) {
        (self.time, self.part, self.order)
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
