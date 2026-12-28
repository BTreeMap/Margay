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
    /// the first time of the visit, and the last
    from: u64,
    until: u64,
    inputs: &'a mut VecDeque<(u64, I)>,
    /// time of the next that is due
    input: u64,
    items: &'a mut [Delivery<M>],
    /// as many as lead to the node
    edges: u32,
    order: &'a mut Order,
    /// there are too few messages for a key to say more than their places
    plain: bool,
    /// messages taken, and the time of the next in order
    taken: usize,
    next: u64,
}

/// the order in which a node gets its messages. kept from visit to visit for its memory
#[derive(Default)]
pub(super) struct Order {
    /// time, edge and place of each message in the bits of one number
    keys: Vec<u64>,
    /// the bits that are the place
    places: u64,
    /// of few messages in groups: how far to shift a key for its group. else 64, and by
    /// message, the group it is in, and by group, where its keys end
    group: u32,
    groups: Vec<u32>,
    ends: Vec<u32>,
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
    from: u64,
    /// all bits, those for the edge, and those for the place
    bits: u32,
    edge: u32,
    place: u32,
}

impl Key {
    /// none if the times are too far apart for 64 bits
    fn new((from, until): (u64, u64), edges: u32, items: usize) -> Option<Key> {
        let (edge, place) = (bits(edges.into()), bits(items as u64));
        let key = Key {
            from,
            bits: bits(until - from) + edge + place,
            edge,
            place,
        };
        (key.bits <= u64::BITS).then_some(key)
    }

    #[inline(always)]
    fn of<M>(self, at: u64, item: &Delivery<M>) -> u64 {
        (item.time.as_ps() - self.from) << (self.edge + self.place)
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
    /// `input`: time of the first of `inputs`. `items`: all of times from `from` to `until`,
    /// those over one edge as they were sent
    #[inline(always)]
    pub(super) fn new(
        (from, until): (u64, u64),
        (inputs, input): (&'a mut VecDeque<(u64, I)>, u64),
        (items, edges): (&'a mut [Delivery<M>], u32),
        order: &'a mut Order,
    ) -> Inbox<'a, M, I> {
        Inbox {
            from,
            until,
            input: if input <= until { input } else { END },
            inputs,
            plain: items.len() < 2 || edges < 2,
            next: if items.is_empty() { END } else { from },
            items,
            edges,
            order,
            taken: 0,
        }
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
        self.next = self.peek().map_or(END, |at| self.items[at].time.as_ps());
    }

    fn make_keys(&mut self) {
        let Order { keys, places, .. } = &mut *self.order;
        keys.clear();
        match Key::new((self.from, self.until), self.edges, self.items.len()) {
            Some(key) => {
                keys.extend((0..).zip(&*self.items).map(|(at, item)| key.of(at, item)));
                *places = key.places();
                keys.sort_unstable();
            }
            None => {
                // places in order, which are keys as well
                let mut by_time: Vec<_> = (0..self.items.len()).collect();
                by_time.sort_by_key(|at| (self.items[*at].time, self.items[*at].from));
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
        (self.taken < self.items.len()).then(|| match self.plain {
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
    pub fn message(&mut self) -> Option<&Delivery<M>> {
        let at = self.peek()?;
        self.taken += 1;
        self.next = self.peek().map_or(END, |at| self.items[at].time.as_ps());
        Some(&self.items[at])
    }

    /// all of the visit, in no order
    pub fn messages(&self) -> impl Iterator<Item = &Delivery<M>> {
        self.items.iter()
    }

    /// whether it can `divide`: messages alone are due, and their times are not far apart
    #[inline(always)]
    pub fn can_divide(&self) -> bool {
        let key = Key::new((self.from, self.until), self.edges, self.items.len());
        self.input == END && key.is_some()
    }

    /// for a node whose parts share nothing: puts each message in one of `groups` groups, and
    /// each group in order when `group` asks for it. that takes less than to sort them all.
    /// `which` may change a message, and gets those over one edge as they were sent
    #[inline(always)]
    pub fn divide(&mut self, groups: u32, mut which: impl FnMut(InEdge, &mut M) -> u32) {
        const MANY: usize = 12;
        let count = self.items.len();
        let key = Key::new((self.from, self.until), self.edges, count).expect("`can_divide`");
        let order = &mut *self.order;
        order.places = key.places();
        order.groups.clear();
        let which = |item: &mut Delivery<M>| which(item.from, &mut item.message);
        order.groups.extend(self.items.iter_mut().map(which));
        let items = (0..).zip(&*self.items).zip(&order.groups);
        if count < MANY && key.bits + bits(groups.into()) < u64::BITS {
            // the group is the first part of a key, and the keys of one are next to each other
            order.group = key.bits;
            let key = |((at, item), group): ((u64, &Delivery<M>), &u32)| {
                u64::from(*group) << key.bits | key.of(at, item)
            };
            order.keys.clear();
            order.keys.extend(items.map(key));
            order.keys.sort_unstable();
            return;
        }
        order.group = u64::BITS;
        order.ends.clear();
        order.ends.resize(groups as usize, 0);
        for group in &order.groups {
            order.ends[*group as usize] += 1;
        }
        let mut before = 0;
        for end in &mut order.ends {
            before += std::mem::replace(end, before);
        }
        if order.keys.len() < count {
            order.keys.resize(count, 0);
        }
        for ((at, item), group) in items {
            let end = &mut order.ends[*group as usize];
            order.keys[*end as usize] = key.of(at, item);
            *end += 1;
        }
    }

    /// the messages of a group, in order. each group once, those before it first, and none left
    /// out that has any
    #[inline(always)]
    pub fn group(&mut self, group: u32) -> impl ExactSizeIterator<Item = &Delivery<M>> {
        let Order {
            keys,
            places,
            group: shift,
            ends,
            ..
        } = &mut *self.order;
        let keys = if *shift < u64::BITS {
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
        let (items, places) = (&*self.items, *places);
        (keys.iter()).map(move |key| &items[(key & places) as usize])
    }

    /// nothing is left that is due
    pub(super) fn is_empty(&self) -> bool {
        self.taken == self.items.len() && self.next_input() == Time::MAX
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
        let last = self.items.iter().map(|item| item.time.as_ps()).max();
        if let Some(checksums) = checksums {
            self.sort();
            let messages = (0..self.items.len()).map(|taken| {
                self.taken = taken;
                self.peek().expect("one of them")
            });
            let messages: Vec<usize> = messages.collect();
            self.taken = 0;
            let mut messages = messages.iter().map(|at| &self.items[*at]).peekable();
            for (time, input) in self.inputs.iter().take(due) {
                while let Some(item) = messages.next_if(|item| item.time.as_ps() < *time) {
                    checksums.message(place, item, bodies);
                }
                checksums.input(place, *time, input);
            }
            messages.for_each(|item| checksums.message(place, item, bodies));
        }
        (
            (due + self.items.len()) as u64,
            last.unwrap_or(0).max(input),
        )
    }
}
