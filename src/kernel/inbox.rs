//! what has come to a node and is due in a visit

use super::bounds::END;
use super::checksum::Checksums;
use super::node::InEdge;
use super::store::{Slot, Store};
use super::time::Time;
use std::collections::VecDeque;
use std::hash::Hash;

/// inputs and messages. at one time inputs come first, and then messages by the edge that
/// brought them, those over one edge as they were sent
pub struct Inbox<'a, M, I> {
    /// that the visit is for
    part: u32,
    /// the first time of the visit, and the last
    from: u64,
    until: u64,
    inputs: &'a mut VecDeque<(u64, I)>,
    /// time of the next that is due
    input: u64,
    items: Items<'a, M>,
    /// as many as lead to the node
    edges: u32,
    order: &'a mut Order,
    /// there are too few messages for a key to say more than their places
    plain: bool,
    /// messages taken, and the time of the next in order
    taken: usize,
    next: u64,
}

/// a message that waits for a visit. it takes 12 bytes beside what crosses the edge
#[derive(Clone, Copy)]
pub(super) struct Item<M> {
    /// ps after the base of the visit: the first time that its pass covers at the part
    after: u32,
    pub(super) from: InEdge,
    pub(super) body: Option<Slot>,
    message: M,
}

impl<M: Copy> Item<M> {
    #[inline(always)]
    pub(super) fn new(base: u64, delivery: &Delivery<M>) -> Item<M> {
        let Delivery {
            time,
            from,
            body,
            message,
        } = *delivery;
        Item {
            after: (time.as_ps() - base) as u32,
            from,
            body,
            message,
        }
    }

    #[inline(always)]
    pub(super) fn time(&self, base: u64) -> u64 {
        base + u64::from(self.after)
    }

    #[inline(always)]
    pub(super) fn at(&self, base: u64) -> Delivery<M> {
        Delivery {
            time: Time::from_ps(self.time(base)),
            from: self.from,
            body: self.body,
            message: self.message,
        }
    }
}

/// the messages of a visit. each has a place: that among `own`, or `1 << shift` and more for
/// what another thread sent
pub(super) struct Items<'a, M> {
    base: u64,
    own: &'a mut [Item<M>],
    others: &'a mut [Vec<Item<M>>],
    count: usize,
    shift: u32,
}

impl<'a, M> Items<'a, M> {
    #[inline(always)]
    pub(super) fn new(
        base: u64,
        own: &'a mut [Item<M>],
        others: &'a mut [Vec<Item<M>>],
    ) -> Items<'a, M> {
        let (mut count, mut most) = (own.len(), own.len());
        for items in &*others {
            count += items.len();
            most = most.max(items.len());
        }
        Items {
            base,
            own,
            others,
            count,
            shift: bits(most as u64),
        }
    }

    /// more than any place
    fn places(&self) -> u64 {
        match self.others.len() as u64 {
            0 => self.count as u64,
            others => (others + 1) << self.shift,
        }
    }

    #[inline(always)]
    fn at(&self, place: usize) -> &Item<M> {
        match self.own.get(place) {
            Some(item) => item,
            None => self.other(place),
        }
    }

    #[inline(never)]
    fn other(&self, place: usize) -> &Item<M> {
        let (items, place) = (place >> self.shift, place & ((1 << self.shift) - 1));
        &self.others[items - 1][place]
    }

    /// in the order of their places
    fn iter(&self) -> impl Iterator<Item = &Item<M>> {
        self.own.iter().chain(self.others.iter().flatten())
    }
}

/// the order in which a node gets its messages. kept from visit to visit for its memory
#[derive(Default)]
pub(super) struct Order {
    /// time, edge and place of each message in the bits of one number, and its group above
    keys: Vec<u64>,
    /// the bits that are the place, and how far to shift a key for its group
    places: u64,
    group: u32,
    /// by group, where its keys end. none if there are few keys: they are in order of group
    ends: Vec<u32>,
    /// a bit for each group that has any
    busy: Vec<u64>,
    /// memory for keys on their way
    unsorted: Vec<u64>,
}

/// a message to a node
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Delivery<M> {
    pub time: Time,
    /// the edge that brings it
    pub from: InEdge,
    /// in `Outbox::bodies`. the node takes it, or sends it on
    pub body: Option<Slot>,
    pub message: M,
}

/// how a key is made
#[derive(Clone, Copy)]
struct Key {
    /// all bits, those for the edge, and those for the place
    bits: u32,
    edge: u32,
    place: u32,
}

impl Key {
    /// none if the times are too far apart for 64 bits. `places`: none is higher
    fn new((base, until): (u64, u64), edges: u32, places: u64) -> Option<Key> {
        let (edge, place) = (bits(edges.into()), bits(places));
        let key = Key {
            bits: bits(until - base) + edge + place,
            edge,
            place,
        };
        (key.bits <= u64::BITS).then_some(key)
    }

    #[inline(always)]
    fn of<M>(self, at: u64, item: &Item<M>) -> u64 {
        u64::from(item.after) << (self.edge + self.place)
            | u64::from(item.from.0) << self.place
            | at
    }

    fn places(self) -> u64 {
        (1 << self.place) - 1
    }
}

/// that a number up to `most` takes
fn bits(most: u64) -> u32 {
    u64::BITS - most.leading_zeros()
}

impl<'a, M: Copy, I> Inbox<'a, M, I> {
    /// of part `part`. `input`: time of the first of `inputs`. `items`: all of times from `from`
    /// to `until`, those over one edge as they were sent
    #[inline(always)]
    pub(super) fn new(
        part: u32,
        (from, until): (u64, u64),
        (inputs, input): (&'a mut VecDeque<(u64, I)>, u64),
        (items, edges): (Items<'a, M>, u32),
        order: &'a mut Order,
    ) -> Inbox<'a, M, I> {
        Inbox {
            part,
            from,
            until,
            input: if input <= until { input } else { END },
            inputs,
            plain: items.others.is_empty() && (items.count < 2 || edges < 2),
            next: if items.count == 0 { END } else { from },
            items,
            edges,
            order,
            taken: 0,
        }
    }

    /// the number of the part that is visited. 0 for a node that has one
    #[inline(always)]
    pub fn part(&self) -> u32 {
        self.part
    }

    /// the last time of the visit
    #[inline(always)]
    pub fn until(&self) -> Time {
        Time::from_ps(self.until)
    }

    /// time of the next input. `Time::MAX`: none is due
    #[inline(always)]
    pub fn next_input(&self) -> Time {
        Time::from_ps(self.input)
    }

    pub fn input(&mut self) -> Option<(Time, I)> {
        if self.input == END {
            return None;
        }
        let (time, input) = self.inputs.pop_front()?;
        let next = self.inputs.front().filter(|(time, _)| *time <= self.until);
        self.input = next.map_or(END, |(time, _)| *time);
        Some((Time::from_ps(time), input))
    }

    /// puts the messages in order, for `next_message` and `message`
    #[inline(always)]
    pub fn sort(&mut self) {
        if !self.plain {
            self.make_keys();
        }
        self.next = self.peek().map_or(END, |at| self.time(at));
    }

    /// of the message at this place
    #[inline(always)]
    fn time(&self, at: usize) -> u64 {
        self.items.at(at).time(self.items.base)
    }

    fn make_keys(&mut self) {
        let Order { keys, places, .. } = &mut *self.order;
        keys.clear();
        match Key::new(
            (self.items.base, self.until),
            self.edges,
            self.items.places(),
        ) {
            Some(key) => {
                let of = |(at, item)| key.of(at, item);
                keys.extend((0..).zip(&*self.items.own).map(of));
                for (nth, others) in (1u64..).zip(&*self.items.others) {
                    keys.extend((nth << self.items.shift..).zip(others).map(of));
                }
                *places = key.places();
                keys.sort_unstable();
            }
            None => {
                // places in order, which are keys as well
                let own = 0..self.items.own.len();
                let others = (1usize..)
                    .zip(&*self.items.others)
                    .flat_map(|(nth, items)| {
                        let first = nth << self.items.shift;
                        first..first + items.len()
                    });
                let mut by_time: Vec<_> = own.chain(others).collect();
                by_time.sort_by_key(|at| (self.items.at(*at).after, self.items.at(*at).from));
                let bits = u64::BITS / 2;
                keys.extend(
                    (0..)
                        .zip(by_time)
                        .map(|(nth, at): (u64, _)| nth << bits | at as u64),
                );
                *places = (1 << bits) - 1;
            }
        }
    }

    /// place of the next message
    #[inline(always)]
    fn peek(&self) -> Option<usize> {
        (self.taken < self.items.count).then(|| match self.plain {
            true => self.taken,
            false => (self.order.keys[self.taken] & self.order.places) as usize,
        })
    }

    /// time of the next message. `Time::MAX`: none is due
    #[inline(always)]
    pub fn next_message(&self) -> Time {
        Time::from_ps(self.next)
    }

    #[inline(always)]
    pub fn message(&mut self) -> Option<Delivery<M>> {
        let at = self.peek()?;
        self.taken += 1;
        self.next = self.peek().map_or(END, |at| self.time(at));
        Some(self.items.at(at).at(self.items.base))
    }

    /// all of the visit, in no order
    pub fn messages(&self) -> impl Iterator<Item = Delivery<M>> {
        self.items.iter().map(|item| item.at(self.items.base))
    }

    /// the bodies of these
    pub(super) fn bodies(&self) -> impl Iterator<Item = Slot> {
        self.items.iter().filter_map(|item| item.body)
    }

    /// whether it can `divide`: messages alone are due, and their times are not far apart. never
    /// if the visit is for one time, as all of `Sequential` are: so a node does everything in
    /// order there, and tests compare that with what it does here
    #[inline(always)]
    pub fn can_divide(&self, groups: u32) -> bool {
        let key = Key::new(
            (self.items.base, self.until),
            self.edges,
            self.items.places(),
        );
        let fits = |key: Key| key.bits + bits(groups.into()) <= u64::BITS;
        self.from < self.until && self.input == END && key.is_some_and(fits)
    }

    /// for a node whose parts share nothing: puts each message in one of `groups` groups, and
    /// each group in order when `group` asks for it. that takes less than to sort them all.
    /// `which` may change a message, and gets those over one edge as they were sent
    #[inline(always)]
    pub fn divide(&mut self, groups: u32, mut which: impl FnMut(InEdge, &mut M) -> u32) {
        const MANY: usize = 12;
        let count = self.items.count;
        let key = Key::new(
            (self.items.base, self.until),
            self.edges,
            self.items.places(),
        );
        let key = key.expect("`can_divide`");
        let Order {
            keys,
            places,
            group: shift,
            ends,
            busy,
            unsorted,
        } = &mut *self.order;
        (*places, *shift) = (key.places(), key.bits);
        busy.clear();
        busy.resize(groups.div_ceil(u64::BITS) as usize, 0);
        if count == 1
            && let [item] = &mut *self.items.own
        {
            let group = which(item.from, &mut item.message);
            busy[group as usize / 64] = 1 << (group % 64);
            ends.clear();
            keys.clear();
            keys.push(u64::from(group) << key.bits | key.of(0, item));
            return;
        }
        let is_many = count >= MANY;
        ends.clear();
        ends.resize(if is_many { groups as usize } else { 0 }, 0);
        unsorted.clear();
        let (mut nth, mut others) = (0u64, self.items.others.iter_mut());
        let mut next = Some(&mut *self.items.own);
        while let Some(items) = next {
            unsorted.extend((nth << self.items.shift..).zip(items).map(|(at, item)| {
                let group = which(item.from, &mut item.message);
                match is_many {
                    true => ends[group as usize] += 1,
                    false => busy[group as usize / 64] |= 1 << (group % 64),
                }
                u64::from(group) << key.bits | key.of(at, item)
            }));
            (nth, next) = (nth + 1, others.next().map(|items| &mut items[..]));
        }
        if !is_many {
            unsorted.sort_unstable();
            return std::mem::swap(keys, unsorted);
        }
        let mut before = 0;
        for (group, end) in ends.iter_mut().enumerate() {
            busy[group / 64] |= u64::from(*end > 0) << (group % 64);
            before += std::mem::replace(end, before);
        }
        if keys.len() < count {
            keys.resize(count, 0);
        }
        for key in &*unsorted {
            let end = &mut ends[(key >> *shift) as usize];
            keys[*end as usize] = *key;
            *end += 1;
        }
    }

    /// a bit for each of the groups from 64 `word` on that has messages
    #[inline(always)]
    pub fn busy(&self, word: usize) -> u64 {
        self.order.busy.get(word).copied().unwrap_or(0)
    }

    /// the messages of a group, in order. each group once, those before it first, and none left
    /// out that has any
    #[inline(always)]
    pub fn group(&mut self, group: u32) -> impl ExactSizeIterator<Item = Delivery<M>> {
        let Order {
            keys,
            places,
            group: shift,
            ends,
            ..
        } = &mut *self.order;
        let keys = if ends.is_empty() {
            let left = &keys[self.taken..];
            let own = left.iter().take_while(|key| *key >> *shift == group.into());
            &left[..own.count()]
        } else {
            let start = group
                .checked_sub(1)
                .map_or(0, |before| ends[before as usize]);
            let keys = &mut keys[start as usize..ends[group as usize] as usize];
            if keys.len() > 1 {
                keys.sort_unstable();
            }
            keys
        };
        self.taken += keys.len();
        let (items, places) = (&self.items, *places);
        (keys.iter()).map(move |key| items.at((key & places) as usize).at(items.base))
    }

    /// nothing is left that is due
    pub(super) fn is_empty(&self) -> bool {
        self.taken == self.items.count && self.next_input() == Time::MAX
    }

    /// before the node has got any: how many inputs and messages there are, and the time of
    /// the last. adds them to the checksum of the node at `place`, in order, if there is one
    #[inline(always)]
    pub(super) fn note<B: Hash>(
        &mut self,
        (checksums, place): (&mut Option<Checksums>, usize),
        bodies: &Store<B>,
    ) -> (u64, u64)
    where
        M: Hash,
        I: Hash,
    {
        let due = match self.input {
            END => 0,
            _ => self.inputs.partition_point(|(time, _)| *time <= self.until),
        };
        let input = due.checked_sub(1).map_or(0, |last| self.inputs[last].0);
        let mut last = 0;
        for items in std::iter::once(&*self.items.own)
            .chain(self.items.others.iter().map(|items| &items[..]))
        {
            for item in items {
                last = last.max(item.after);
            }
        }
        if let Some(checksums) = checksums {
            self.sort();
            let messages = (0..self.items.count).map(|taken| {
                self.taken = taken;
                self.peek().expect("one of them")
            });
            let messages: Vec<usize> = messages.collect();
            self.taken = 0;
            let at = |at: &usize| self.items.at(*at).at(self.items.base);
            let mut messages = messages.iter().map(at).peekable();
            for (time, input) in self.inputs.iter().take(due) {
                while let Some(item) = messages.next_if(|item| item.time.as_ps() < *time) {
                    checksums.message(place, &item, bodies);
                }
                checksums.input(place, *time, input);
            }
            messages.for_each(|item| checksums.message(place, &item, bodies));
        }
        let last = match self.items.count {
            0 => input,
            _ => input.max(self.items.base + u64::from(last)),
        };
        ((due + self.items.count) as u64, last)
    }
}
