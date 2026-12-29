//! the messages to come. `Sequential` has them in one queue. `Parallel` has them by part and
//! pass: a visit takes all that a part has for its pass, and sorts keys for them

use super::bounds::{self, Bounds, END, NEAR, Now};
use super::calendar::Calendar;
use super::edges::Edges;
use super::inbox::{Delivery, Item, Ties};
use super::store::Store;
use super::wheel::Wheel;
use std::cmp::Ordering;
use std::collections::BinaryHeap;
use std::ops::Range;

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
struct Cell {
    /// `Visit::lag`
    lag: u64,
    /// when it has something to do though no message comes: an input, or what it has set
    next: u64,
    /// the pass that the calendar has the part for on that account
    listed: u64,
    /// it has so many lists in `Cells::lists`, from this place on: one for each pass kept, by its
    /// number modulo how many they are
    kept: u32,
    first: u32,
    /// as many bits of size as its last messages took
    size: u32,
    /// the first of those in `Cells::handed` that are for it. `NOTHING`: none
    handed: u32,
}

const NOTHING: u32 = u32::MAX;

impl Cell {
    /// the place of the list for a pass
    #[inline(always)]
    fn list(&self, pass: u64) -> usize {
        self.first as usize + (pass as usize & (self.kept as usize - 1))
    }

    fn lists(&self) -> Range<usize> {
        self.first as usize..self.first as usize + self.kept as usize
    }
}

/// memory for messages, or for their bodies, by bits of size. what a visit has just read is in
/// the cache, and is where the next ones are written
struct Free<T> {
    sizes: [Vec<Vec<T>>; 32],
    /// keeps no more than this of a size. threads hand each other memory with messages in it,
    /// and one may get more than it gives
    most: usize,
}

impl<T> Free<T> {
    fn new(most: usize) -> Free<T> {
        Free {
            sizes: std::array::from_fn(|_| Vec::new()),
            most,
        }
    }

    fn take(&mut self, size: u32) -> Vec<T> {
        let items = self.sizes[size as usize].pop();
        items.unwrap_or_else(|| Vec::with_capacity(1 << size))
    }

    /// `items` is full: moves it to twice as much memory, or to `size` if it has none
    #[inline(never)]
    fn widen(&mut self, items: &mut Vec<T>, size: u32) {
        if items.is_empty()
            && let free = &mut self.sizes[size as usize]
            && let Some(more) = free.last_mut()
        {
            // straight from there to here
            std::mem::swap(items, more);
            free.pop();
            return;
        }
        let size = items.capacity().checked_ilog2().map_or(size, |now| now + 1);
        let mut more = self.take(size);
        if !items.is_empty() {
            more.append(items);
            self.give(std::mem::take(items));
        }
        *items = more;
    }

    /// moves `items` to where `more` fit in as well
    #[inline(never)]
    fn widen_for(&mut self, items: &mut Vec<T>, more: usize) {
        let mut to = self.take(bits(items.len() + more));
        to.append(items);
        self.give(std::mem::replace(items, to));
    }

    #[inline(always)]
    fn give(&mut self, mut items: Vec<T>) {
        let size = items.capacity().checked_ilog2();
        // none for a type without a size, whose capacity has no end
        if let Some(free) = size.and_then(|size| self.sizes.get_mut(size as usize))
            && free.len() < self.most
        {
            items.clear();
            free.push(items);
        }
    }
}

/// a copy of a run has memory of its own
impl<T> Clone for Free<T> {
    fn clone(&self) -> Free<T> {
        Free::new(self.most)
    }
}

/// for so many messages
#[inline(always)]
fn bits(items: usize) -> u32 {
    (items as u32).next_power_of_two().ilog2().max(SMALL)
}

/// what a part gets
pub(super) struct Visit<M> {
    /// the first time that it is for, and the last
    pub(super) times: (u64, u64),
    /// that of its messages
    pub(super) base: u64,
    /// all messages of these times
    pub(super) items: Vec<Item<M>>,
}

/// where a message goes: a pass and its slot, which is a place in `Cells::lists`, with the base of
/// its messages and the time from which on others go elsewhere
pub(super) struct Near {
    pub(super) pass: u64,
    pub(super) slot: u32,
    pub(super) base: u64,
    pub(super) until: u64,
}

/// messages in the order sent, and the bodies of those that have one
type Packed<M, B> = (Vec<Item<M>>, Vec<B>);

/// what a thread has for the parts of another in a phase, by their places there
pub(super) struct Mail<M, B> {
    lists: Vec<(u32, Packed<M, B>)>,
    /// from lists with fewer than `MANY`, and their bodies. a list as it is would be one more
    /// piece of memory that the thread there has to wait for
    single: Vec<(u32, Item<M>)>,
    bodies: Vec<B>,
}

const MANY: usize = 8;

impl<M, B> Default for Mail<M, B> {
    fn default() -> Mail<M, B> {
        Mail {
            lists: Vec::new(),
            single: Vec::new(),
            bodies: Vec::new(),
        }
    }
}

/// what the parts on one thread have to come, by place, and after them what it has sent to
/// those of other threads: that stays here until the pass it is for
#[derive(Clone)]
pub(super) struct Cells<M, B> {
    cells: Vec<Cell>,
    /// messages in the order they were sent here. a list that is empty has no memory
    lists: Vec<Vec<Item<M>>>,
    /// how many are of this thread
    pub(super) own: u32,
    /// from other threads, for the pass in progress: messages for one part, and the next that
    /// are for it
    handed: Vec<(Packed<M, B>, u32)>,
    pub(super) calendar: Calendar,
    /// the pass in progress
    now: Now,
    /// the run has done all that was due before this time
    begun: u64,
    free: Free<Item<M>>,
    free_bodies: Free<B>,
    /// each for the first pass in which its own is among those kept
    far: Wheel<(u32, Delivery<M>)>,
    /// what a run left in passes that the next cannot go back to
    left: Vec<(u32, Delivery<M>)>,
}

impl<M, B> Cells<M, B> {
    /// for `Sequential`
    pub(super) fn none() -> Cells<M, B> {
        Cells::new(0, Calendar::new((1, 0), 1, Vec::new()), &[])
    }

    /// `own`: how many parts are of this thread. `ahead`: by place, how many passes after the
    /// one in progress most messages are for
    pub(super) fn new(own: u32, calendar: Calendar, ahead: &[u64]) -> Cells<M, B> {
        let mut lists = 0;
        let cell = |(visit, ahead): (&bounds::Visit, &u64)| {
            // one that takes long to send is for a later pass than others
            let kept = (*ahead).min(MOST) + calendar.back + 2;
            let kept = kept.next_power_of_two().clamp(LEAST, MOST) as u32;
            let first = lists;
            lists += kept;
            Cell {
                lag: visit.lag,
                next: NEVER,
                listed: NONE,
                kept,
                first,
                size: SMALL,
                handed: NOTHING,
            }
        };
        let cells: Vec<_> = calendar.visits().iter().zip(ahead).map(cell).collect();
        Cells {
            own,
            handed: Vec::new(),
            cells,
            lists: (0..lists).map(|_| Vec::new()).collect(),
            now: calendar.bounds.now(0),
            begun: 0,
            free: Free::new(ahead.len().max(64)),
            free_bodies: Free::new(ahead.len().max(64)),
            calendar,
            far: Wheel::default(),
            left: Vec::new(),
        }
    }
}

impl<M: Copy, B> Cells<M, B> {
    /// where a message to a part goes that arrives at `time`. none if it has to be `put_off`
    #[inline(always)]
    pub(super) fn near(&self, place: u32, time: u64) -> Option<Near> {
        let (calendar, cell) = (&self.calendar, &self.cells[place as usize]);
        let pass = calendar.bounds.pass_of(cell.lag, time);
        if pass + calendar.back >= calendar.front + u64::from(cell.kept) {
            return None;
        }
        let (base, last) = calendar.bounds.now(pass).window(cell.lag);
        Some(Near {
            pass,
            slot: cell.list(pass) as u32,
            base,
            until: last + 1,
        })
    }

    /// the messages of a slot, if there is memory for one more
    #[inline(always)]
    pub(super) fn list(&mut self, slot: u32) -> Option<&mut Vec<Item<M>>> {
        let list = self.lists.get_mut(slot as usize);
        list.filter(|list| list.len() < list.capacity())
    }

    /// the messages of a slot that has any, with memory for `more`
    #[inline(always)]
    pub(super) fn list_for(&mut self, slot: u32, more: usize) -> Option<&mut Vec<Item<M>>> {
        let list = self.lists.get_mut(slot as usize)?;
        if list.is_empty() {
            return None;
        }
        if list.capacity() - list.len() < more {
            self.free.widen_for(list, more);
        }
        Some(list)
    }

    /// where a message for this pass and slot of a part is written
    #[inline(always)]
    pub(super) fn room(&mut self, place: u32, pass: u64, slot: u32) -> &mut Vec<Item<M>> {
        let items = &mut self.lists[slot as usize];
        // so the calendar hears of the first message for each slot
        let is_right = !items.is_empty() || items.capacity() == 0;
        debug_assert!(is_right, "a slot that is empty has no memory");
        if items.len() == items.capacity() {
            if items.is_empty() {
                self.calendar.add(place, pass);
            }
            self.free.widen(items, self.cells[place as usize].size);
        }
        items
    }

    pub(super) fn push(&mut self, place: u32, item: Delivery<M>) {
        let time = item.time.as_ps();
        match self.near(place, time) {
            Some(Near {
                pass, slot, base, ..
            }) => self.room(place, pass, slot).push(Item::new(base, &item)),
            None => self.put_off(place, item),
        }
    }

    #[inline(never)]
    pub(super) fn put_off(&mut self, place: u32, item: Delivery<M>) {
        let (calendar, cell) = (&self.calendar, &self.cells[place as usize]);
        let pass = calendar.bounds.pass_of(cell.lag, item.time.as_ps());
        let first = pass + calendar.back + 1 - u64::from(cell.kept);
        self.far.put(first, (place, item));
    }

    /// the first part from `from` on that is of another thread and gets something in `phase` of
    /// the pass in progress. `hand_over` follows
    pub(super) fn away(&mut self, phase: u32, from: u32) -> Option<u32> {
        self.calendar.visit(phase, from.max(self.own))
    }

    /// puts what the part at `place` gets in this pass into `mail`, for its place `there`
    pub(super) fn hand_over(
        &mut self,
        (place, there): (u32, u32),
        mail: &mut Mail<M, B>,
        store: &mut Store<B>,
    ) {
        let cell = &mut self.cells[place as usize];
        let items = std::mem::take(&mut self.lists[cell.list(self.now.pass)]);
        cell.size = bits(items.len());
        if items.len() < MANY {
            store.pack(&items, &mut mail.bodies);
            (mail.single).extend(items.iter().map(|item| (there, *item)));
            self.free.give(items);
        } else {
            let mut bodies = self.free_bodies.take(cell.size);
            store.pack(&items, &mut bodies);
            mail.lists.push((there, (items, bodies)));
        }
    }

    /// takes in what another thread has for parts that this phase visits
    pub(super) fn take_over(&mut self, mail: &mut Mail<M, B>, store: &mut Store<B>) {
        for (place, packed) in mail.lists.drain(..) {
            self.calendar.add(place, self.now.pass);
            let cell = &mut self.cells[place as usize];
            let next = std::mem::replace(&mut cell.handed, self.handed.len() as u32);
            self.handed.push((packed, next));
        }
        let items = mail.single.iter_mut().map(|(_, item)| item);
        store.unpack(items, &mut mail.bodies);
        for (place, item) in mail.single.drain(..) {
            let pass = self.now.pass;
            let slot = self.cells[place as usize].list(pass) as u32;
            self.room(place, pass, slot).push(item);
        }
    }

    /// puts what other threads have for a part with what the thread itself has, after that: if
    /// some came over the same edge, that was in a run before
    #[inline(never)]
    fn join(&mut self, place: u32, store: &mut Store<B>) {
        let cell = &mut self.cells[place as usize];
        let list = cell.list(self.now.pass);
        let mut own = std::mem::take(&mut self.lists[list]);
        let mut next = std::mem::replace(&mut cell.handed, NOTHING);
        while next != NOTHING {
            let (mut items, mut bodies);
            ((items, bodies), next) = std::mem::take(&mut self.handed[next as usize]);
            store.unpack(items.iter_mut(), &mut bodies);
            self.free_bodies.give(bodies);
            if own.is_empty() {
                std::mem::swap(&mut own, &mut items);
            } else if own.len() + items.len() > own.capacity() {
                self.free.widen_for(&mut own, items.len());
            }
            own.append(&mut items);
            self.free.give(items);
        }
        self.lists[list] = own;
    }

    /// goes on to `pass`. there is nothing to do in the passes before it
    pub(super) fn turn(&mut self, pass: u64) {
        self.handed.clear();
        self.calendar.turn(pass);
        self.now = self.calendar.bounds.now(pass);
        // before this pass sends anything: of two messages that arrive over one edge at one
        // time, the one sent first is in the cell first
        let front = self.calendar.front;
        if !self.far.skips(front) {
            let mut far = std::mem::take(&mut self.far);
            far.take(front, |_, (place, item)| self.push(place, item));
            self.far = far;
        }
    }

    /// the first pass from `pass` on that has something to do
    pub(super) fn soonest(&self, pass: u64) -> Option<u64> {
        // what is far waits until it is among those kept
        let far = self.far.soonest().map(|first| first.max(pass));
        self.calendar.soonest(pass).into_iter().chain(far).min()
    }

    /// begins the visit of a part: the first and the last time that it is for, and the messages
    /// of these. none if it has nothing to do. `until`: when the run ends, which may be within
    /// the pass, or before it for this part
    #[inline(always)]
    pub(super) fn open(
        &mut self,
        place: u32,
        until: u64,
        store: &mut Store<B>,
    ) -> Option<Visit<M>> {
        if self.cells[place as usize].handed != NOTHING {
            self.join(place, store);
        }
        let (pass, cell) = (self.now.pass, &mut self.cells[place as usize]);
        let (from, last) = self.now.window(cell.lag);
        if cell.listed <= pass {
            cell.listed = NONE;
        }
        let kept = &mut self.lists[cell.list(pass)];
        let is_due = |item: &Item<M>| item.time(from) <= until;
        let gets_any = match until < last {
            true => kept.iter().any(is_due),
            false => !kept.is_empty(),
        };
        if cell.next > last.min(until) && !gets_any {
            if !kept.is_empty() {
                self.leave(place, from);
            }
            // what it had to do here may have moved to a later time
            self.wake(place);
            return None;
        }
        let mut items = std::mem::take(kept);
        if until < last && !items.iter().all(is_due) {
            std::mem::swap(kept, &mut items);
            if gets_any {
                items = self.free.take(cell.size);
                items.extend(kept.extract_if(.., |item| is_due(item)));
            }
            self.leave(place, from);
        }
        Some(Visit {
            times: (from.max(self.begun), last.min(until)),
            base: from,
            items,
        })
    }

    /// what a part has left of the pass in progress is for the next run
    fn leave(&mut self, place: u32, base: u64) {
        if self.calendar.back > 0 {
            // which comes back to it
            return self.calendar.add(place, self.now.pass);
        }
        let list = self.cells[place as usize].list(self.now.pass);
        let items = std::mem::take(&mut self.lists[list]);
        (self.left).extend(items.iter().map(|item| (place, item.at(base))));
        self.free.give(items);
    }

    /// ends it. `next`: when the part has something to do if no message comes. `items`: from
    /// `open`, for their memory
    #[inline(always)]
    pub(super) fn close(&mut self, place: u32, next: u64, items: Vec<Item<M>>) {
        let cell = &mut self.cells[place as usize];
        if !items.is_empty() {
            cell.size = bits(items.len());
            self.free.give(items);
        }
        cell.next = next;
        self.wake(place);
    }

    /// the calendar has the part at `Cell::next`, unless it has it sooner
    #[inline(always)]
    fn wake(&mut self, place: u32) {
        let cell = &mut self.cells[place as usize];
        if cell.next < NEVER {
            let pass = self.calendar.bounds.pass_of(cell.lag, cell.next);
            if pass < cell.listed {
                cell.listed = pass;
                self.calendar.add(place, pass);
            }
        }
    }

    /// a run begins, or goes on. returns the first pass that has something to do. `begun`:
    /// nothing is to come before
    pub(super) fn go_on(&mut self, begun: u64) -> Option<u64> {
        self.begun = begun;
        self.soonest(self.calendar.pass())
    }

    /// a run ends in the middle of some passes, and the next goes back to the first of them.
    /// returns the time of all that is to come, if these are too many: all threads are to
    /// `rearrange` then
    pub(super) fn stop(&mut self, store: &mut Store<B>) -> Option<u64> {
        // what was taken over for a pass that is not done
        if !self.handed.is_empty() {
            (0..self.own).for_each(|place| self.join(place, store));
        }
        debug_assert!(
            self.are_listed(),
            "a part is in the calendar when it is due"
        );
        if self.calendar.back > 0 {
            self.calendar.reopen();
            return None;
        }
        let near = self
            .kept()
            .filter(|(_, list, _)| !self.lists[*list].is_empty());
        let near = near.flat_map(|(_, list, base)| {
            let items = self.lists[list].iter();
            let base = base();
            items.map(move |item| item.time(base))
        });
        let far = self.far.iter().chain(&self.left);
        let far = far.map(|(_, item)| item.time.as_ps());
        let next = self.cells.iter().map(|cell| cell.next);
        near.chain(far).chain(next).min()
    }

    /// every list, by part and pass, with its place in `lists` and its base
    fn kept(&self) -> impl Iterator<Item = (u32, usize, impl Fn() -> u64)> {
        let bounds = self.calendar.bounds;
        let first = self.calendar.front.saturating_sub(self.calendar.back);
        (0..).zip(&self.cells).flat_map(move |(place, cell)| {
            (first..first + u64::from(cell.kept)).map(move |pass| {
                let base = move || bounds.now(pass).window(cell.lag).0;
                (place, cell.list(pass), base)
            })
        })
    }

    /// whether the calendar has every part no later than at `Cell::next`
    fn are_listed(&self) -> bool {
        (0..).zip(&self.cells).all(|(place, cell)| {
            let due = |next| self.calendar.bounds.pass_of(cell.lag, next);
            cell.next == NEVER
                || cell.listed <= due(cell.next) && self.calendar.has(place, cell.listed)
        })
    }

    /// whether an input at `time` is for a pass too long over to go back to
    pub(super) fn is_early(&self, place: u32, time: u64) -> bool {
        let (calendar, lag) = (&self.calendar, self.cells[place as usize].lag);
        calendar.bounds.pass_of(lag, time) + calendar.back < calendar.front
    }

    /// begins with the pass of `first` again, before which nothing is to come
    #[inline(never)]
    pub(super) fn rearrange(&mut self, first: u64, edges: &mut Edges) {
        let mut items = Vec::new();
        for (place, list, base) in self.kept() {
            if !self.lists[list].is_empty() {
                let base = base();
                items.extend(self.lists[list].iter().map(|item| (place, item.at(base))));
            }
        }
        self.lists.fill_with(Vec::new);
        self.calendar.clear(self.calendar.bounds.pass_of(0, first));
        edges.forget();
        items.append(&mut self.left);
        items.extend(std::mem::take(&mut self.far).into_entries());
        // stable: over one edge as they were sent
        items.sort_by_key(|(_, item)| item.time);
        for (place, item) in items {
            self.push(place, item);
        }
        for place in 0..self.cells.len() as u32 {
            self.cells[place as usize].listed = NONE;
            self.wake(place);
        }
        // an input may be given for a pass before
        self.calendar.reopen();
    }

    /// the part has an input at `time`, which is not early. between runs
    pub(super) fn expect(&mut self, place: u32, time: u64) {
        let cell = &mut self.cells[place as usize];
        cell.next = time.min(cell.next);
        self.wake(place);
    }

    /// the part gets nothing more
    pub(super) fn silence(&mut self, place: u32) {
        let cell = &mut self.cells[place as usize];
        cell.next = NEVER;
        self.lists[cell.lists()].fill_with(Vec::new);
    }

    /// the least time of anything to come. between runs
    pub(super) fn least(&self) -> Option<u64> {
        let Bounds { step, last, .. } = self.calendar.bounds;
        // what a pass has comes no sooner than this
        let begins = |pass: u64| pass.saturating_mul(step).saturating_sub(last);
        let mut least = NEVER;
        let mut next = self.calendar.soonest(self.calendar.pass());
        while let Some(pass) = next.filter(|pass| begins(*pass) < least)
            && self.calendar.is_near(pass)
        {
            let now = self.calendar.bounds.now(pass);
            for place in self.calendar.places(pass) {
                let cell = &self.cells[place as usize];
                let (base, _) = now.window(cell.lag);
                let times = (self.lists[cell.list(pass)].iter()).map(|item| item.time(base));
                least = times.chain([cell.next, least]).min().unwrap_or(least);
            }
            next = self.calendar.soonest(pass + 1);
        }
        if next.is_some_and(|pass| begins(pass) < least) {
            let next = self.cells.iter().map(|cell| cell.next);
            least = next.chain([least]).min()?;
        }
        if self.far.soonest().is_some_and(|pass| begins(pass) < least) {
            let far = self.far.iter().map(|(_, item)| item.time.as_ps());
            least = far.chain([least]).min()?;
        }
        Some(least).filter(|time| *time < NEVER)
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
    pub(super) fn take(&mut self, (time, part): (u64, u32), ties: Ties, items: &mut Vec<Item<M>>) {
        items.clear();
        while self.peek() == Some((time, part)) {
            let item = self.pending.pop().and_then(|least| least.item);
            items.extend(item.map(|item| Item::new(time, &item)));
        }
        if items.len() > 1 {
            // stable: over one edge as they were sent
            items.sort_by_key(|item| (ties.draw(time, item.from), item.from));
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
