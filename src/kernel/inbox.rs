//! what has come to a node and is due in a visit

use super::bounds::END;
use super::checksum::Checksums;
use super::node::{InEdge, NodeId};
use super::store::{Slot, Store};
use super::time::Time;
use std::collections::VecDeque;
use std::hash::Hash;

/// inputs and messages. at one time inputs come first, and then messages in an order of their
/// edges that is drawn for each time and node. those over one edge come as they were sent
pub struct Inbox<'a, M, I> {
    /// that the visit is for
    part: u32,
    /// the first time of the visit, and the last
    from: u64,
    until: u64,
    inputs: &'a mut VecDeque<(u64, I)>,
    /// time of the next that is due
    input: u64,
    /// so many messages, those over one edge as they were sent. their times are after `base`
    items: &'a mut Vec<Item<M>>,
    count: usize,
    base: u64,
    ties: Ties,
    order: &'a mut Order,
    /// `items` are in order
    plain: bool,
    /// messages taken, and the time of the next in order
    taken: usize,
    next: u64,
}

/// a message that waits for a visit
#[derive(Clone, Copy)]
pub(super) struct Item<M> {
    /// ps after the base of the visit: the first time that its pass covers at the part
    pub(super) after: u32,
    pub(super) from: InEdge,
    pub(super) body: Option<Slot>,
    pub(super) message: M,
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

impl<M: Copy> Item<M> {
    #[inline(always)]
    pub(super) fn new(base: u64, delivery: &Delivery<M>) -> Item<M> {
        let Delivery {
            time,
            from,
            body,
            message,
        } = *delivery;
        let after = time.as_ps() - base;
        debug_assert!(after <= u32::MAX.into(), "a pass has less than 2^32 ps");
        Item {
            after: after as u32,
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

/// the order of what reaches a node at one time over several edges. packets that arrive in the same
/// picosecond are a little apart in reality, in one order as often as in another. with a fixed
/// order the first edge would win every tie, and behind a full queue, where all packets keep the
/// beat of its port, one sender would never lose any and another nearly all
#[derive(Clone, Copy)]
pub(super) struct Ties {
    salt: u64,
    /// the bits of a draw that count, of 32. of two draws that are equal in these the lower edge
    /// goes first
    mask: u64,
    /// how many of 32 are left beside a draw and an edge
    left: u32,
}

impl Ties {
    /// at a node that so many edges lead to
    #[inline(always)]
    pub(super) fn new(seed: u64, node: NodeId, edges: u32) -> Ties {
        let edge = bits(edges.saturating_sub(1).into());
        let draw = 16u32.saturating_sub(edge).clamp(4, 8);
        Ties {
            salt: seed.wrapping_add(u64::from(node.0).wrapping_mul(0x9E37_79B9_7F4A_7C15)),
            mask: (u32::MAX << (u32::BITS - draw)).into(),
            left: (u32::BITS - draw).saturating_sub(edge),
        }
    }

    /// for times that count from `base`
    #[inline(always)]
    fn since(self, base: u64) -> Ties {
        Ties {
            salt: self.salt.wrapping_add(base),
            ..self
        }
    }

    /// what comes over `from` at `time`. the least goes first
    #[inline(always)]
    pub(super) fn draw(self, time: u64, from: InEdge) -> u64 {
        let edge = u64::from(from.0).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        let mixed = self.salt.wrapping_add(time).wrapping_add(edge);
        ((mixed ^ mixed >> 25).wrapping_mul(0x94D0_49BB_1331_11EB) >> 32) & self.mask
    }
}

/// the order in which a node gets its messages. kept from visit to visit for its memory
#[derive(Default)]
pub(super) struct Order {
    /// for each message its time in ps after the base, and in the lower 32 bits its draw, its edge
    /// and its place among `Inbox::items`
    keys: Vec<u64>,
    /// the bits that are the place
    places: u64,
    /// what `Inbox::divide` got for each message, by place
    sorts: Vec<Sort>,
    /// by group how many messages it has, and then where their keys end. and a bit for each group
    /// that has any. all 0 between two visits
    ends: Vec<u32>,
    busy: Vec<u64>,
    /// the word of `busy` to go on at
    word: usize,
}

/// what a node says of a message in `Inbox::divide`
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Sort {
    pub group: u32,
    /// for `Group::note`, so that it need not look at the message again
    pub note: u32,
}

/// the messages of one group that a node has made with `Inbox::divide`
pub struct Group<'a, M> {
    keys: &'a mut [u64],
    places: u64,
    sorts: &'a [Sort],
    items: &'a mut Vec<Item<M>>,
    base: u64,
}

/// where a message of a group is
#[derive(Clone, Copy, PartialEq, Eq, Default, Debug)]
pub struct Place(u32);

impl Place {
    #[inline(always)]
    pub fn index(self) -> usize {
        self.0 as usize
    }

    #[inline(always)]
    pub(crate) fn from_index(index: usize) -> Place {
        Place(index as u32)
    }
}

impl<M: Copy> Group<'_, M> {
    #[inline(always)]
    pub fn len(&self) -> usize {
        self.keys.len()
    }

    #[inline(always)]
    pub fn is_empty(&self) -> bool {
        self.keys.is_empty()
    }

    /// when message `nth` comes, and where it is. they are in order
    #[inline(always)]
    pub fn get(&self, nth: usize) -> Option<(Time, Place)> {
        self.keys.get(nth).map(|key| self.at(*key))
    }

    /// that of all
    #[inline(always)]
    pub fn places(&self) -> impl Iterator<Item = (Time, Place)> {
        self.keys.iter().map(|key| self.at(*key))
    }

    /// the place of message `nth` among all that the node gets at that time, in any group
    #[inline(always)]
    pub(crate) fn rank(&self, nth: usize) -> u32 {
        self.keys[nth] as u32
    }

    #[inline(always)]
    fn at(&self, key: u64) -> (Time, Place) {
        let time = Time::from_ps(self.base + (key >> 32));
        (time, Place((key & self.places) as u32))
    }

    /// `Place::index` of the next message that is added. all others have a lower one
    #[inline(always)]
    pub(crate) fn end(&self) -> usize {
        self.items.len()
    }

    /// what `Sort` said of a message
    #[inline(always)]
    pub fn note(&self, place: Place) -> u32 {
        self.sorts[place.index()].note
    }

    /// a message where it is, and its body. the node may change it before it sends it on
    #[inline(always)]
    pub fn message(&mut self, place: Place) -> (&mut M, Option<Slot>) {
        let item = &mut self.items[place.index()];
        (&mut item.message, item.body)
    }

    /// the edge that brought a message
    #[inline(always)]
    pub fn from(&self, place: Place) -> InEdge {
        self.items[place.index()].from
    }

    #[inline(always)]
    pub(super) fn items(&self) -> &[Item<M>] {
        self.items
    }

    /// a message that a node has kept from a visit before, to be sent on with the others
    #[inline(always)]
    pub fn add(&mut self, message: &M, body: Option<Slot>) -> Place {
        let place = Place(self.items.len() as u32);
        self.items.push(Item {
            after: 0,
            from: InEdge(0),
            body,
            message: *message,
        });
        place
    }

    #[inline(always)]
    pub fn iter(&self) -> impl Iterator<Item = Delivery<M>> {
        let item = |key: &u64| &self.items[(key & self.places) as usize];
        self.keys.iter().map(move |key| item(key).at(self.base))
    }
}

/// bits that a number up to `most` takes
fn bits(most: u64) -> u32 {
    u64::BITS - most.leading_zeros()
}

impl<'a, M: Copy, I> Inbox<'a, M, I> {
    /// of part `part`. `input`: time of the first of `inputs`. `items`: all of times from `from`
    /// to `until`, those over one edge as they were sent, over `edges` edges at most
    #[inline(always)]
    pub(super) fn new(
        part: u32,
        (from, until): (u64, u64),
        (inputs, input): (&'a mut VecDeque<(u64, I)>, u64),
        (base, items, edges): (u64, &'a mut Vec<Item<M>>, u32),
        (ties, order): (Ties, &'a mut Order),
    ) -> Inbox<'a, M, I> {
        Inbox {
            part,
            from,
            until,
            input: if input <= until { input } else { END },
            inputs,
            plain: items.len() < 2 || edges < 2,
            next: if items.is_empty() { END } else { from },
            count: items.len(),
            items,
            base,
            ties,
            order,
            taken: 0,
        }
    }

    /// the number of the part that is visited. 0 for a node that has one
    #[inline(always)]
    pub fn part(&self) -> u32 {
        self.part
    }

    /// the first time of the visit
    #[inline(always)]
    pub fn since(&self) -> Time {
        Time::from_ps(self.from)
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
        self.next = self.time(self.taken);
    }

    /// the bits of a key that are the place, if the draw and the edge have room above it
    #[inline(always)]
    fn place_bits(&self) -> Option<u32> {
        let place = bits(self.items.len() as u64);
        (place <= self.ties.left).then_some(place)
    }

    fn make_keys(&mut self) {
        let (known, ties) = (self.place_bits(), self.ties.since(self.base));
        let Order { keys, places, .. } = &mut *self.order;
        keys.clear();
        let items = (0..).zip(self.items.iter());
        if let Some(known) = known {
            *places = (1 << known) - 1;
            keys.extend(items.map(|(place, item)| key(ties, 1 << known, place, item)));
            keys.sort_unstable();
        } else {
            *places = u32::MAX.into();
            keys.extend(items.map(|(place, item)| u64::from(item.after) << 32 | place));
            keys.sort_unstable_by_key(|key| {
                let item = &self.items[*key as u32 as usize];
                (
                    key >> 32,
                    ties.draw(item.after.into(), item.from),
                    item.from,
                    *key,
                )
            });
        }
    }

    /// time of the message that is number `nth` in order. `END`: there is none
    #[inline(always)]
    fn time(&self, nth: usize) -> u64 {
        match self.plain {
            true => (self.items.get(nth)).map_or(END, |item| item.time(self.base)),
            false if nth < self.items.len() => self.base + (self.order.keys[nth] >> 32),
            false => END,
        }
    }

    /// time of the next message. `Time::MAX`: none is due
    #[inline(always)]
    pub fn next_message(&self) -> Time {
        Time::from_ps(self.next)
    }

    #[inline(always)]
    pub fn message(&mut self) -> Option<Delivery<M>> {
        let place = self.place(self.taken)?;
        self.taken += 1;
        self.next = self.time(self.taken);
        Some(self.items[place].at(self.base))
    }

    #[inline(always)]
    fn place(&self, nth: usize) -> Option<usize> {
        (nth < self.items.len()).then(|| match self.plain {
            true => nth,
            false => (self.order.keys[nth] & self.order.places) as usize,
        })
    }

    /// all of the visit, in no order
    pub fn messages(&self) -> impl Iterator<Item = Delivery<M>> {
        self.items.iter().map(|item| item.at(self.base))
    }

    /// the bodies of these
    pub(super) fn bodies(&self) -> impl Iterator<Item = Slot> {
        self.items.iter().filter_map(|item| item.body)
    }

    /// whether it can `divide`: messages alone are due. never if the visit is for one time, as
    /// all of `Sequential` are: so a node does everything in order there, and tests compare that
    /// with what it does here
    #[inline(always)]
    pub fn can_divide(&self) -> bool {
        self.from < self.until && self.input == END && self.place_bits().is_some()
    }

    /// how many messages the visit has
    #[inline(always)]
    pub fn count(&self) -> usize {
        self.count
    }

    /// for a node whose parts share nothing: puts the messages in so many groups, and `next_group`
    /// gives one after the other. that takes less than to put them all in order. `which` may
    /// change a message. it gets those over one edge as they were sent
    #[inline(always)]
    pub fn divide(&mut self, count: u32, mut which: impl FnMut(InEdge, &mut M) -> Sort) {
        let place_bits = self.place_bits().expect("`can_divide`");
        let ties = self.ties.since(self.base);
        let Order {
            keys,
            places,
            sorts,
            ends,
            busy,
            word,
        } = &mut *self.order;
        if ends.len() < count as usize {
            ends.resize(count as usize, 0);
            busy.resize(count.div_ceil(u64::BITS) as usize, 0);
        }
        let ends = &mut ends[..count as usize];
        *word = 0;
        sorts.clear();
        sorts.extend(self.items.iter_mut().map(|item| {
            let sort = which(item.from, &mut item.message);
            ends[sort.group as usize] += 1;
            busy[sort.group as usize / 64] |= 1 << (sort.group % 64);
            sort
        }));
        let mut before = 0;
        for (first, busy) in (0..).step_by(64).zip(&*busy) {
            let mut left = *busy;
            while left != 0 {
                let end = &mut ends[first + left.trailing_zeros() as usize];
                before += std::mem::replace(end, before);
                left &= left - 1;
            }
        }
        *places = (1 << place_bits) - 1;
        if keys.len() < self.items.len() {
            keys.resize(self.items.len(), 0);
        }
        for (place, (item, sort)) in self.items.iter().zip(sorts.iter()).enumerate() {
            let end = &mut ends[sort.group as usize];
            keys[*end as usize] = key(ties, 1 << place_bits, place as u64, item);
            *end += 1;
        }
    }

    /// the next group that has messages, by number. none is to be left at the end of the visit
    #[inline(always)]
    pub fn next_group(&mut self) -> Option<(u32, Group<'_, M>)> {
        if self.taken == self.count {
            return None;
        }
        let Order {
            keys,
            places,
            sorts,
            ends,
            busy,
            word,
        } = &mut *self.order;
        while busy[*word] == 0 {
            *word += 1;
        }
        let group = *word * 64 + busy[*word].trailing_zeros() as usize;
        busy[*word] &= busy[*word] - 1;
        let end = std::mem::take(&mut ends[group]) as usize;
        let keys = &mut keys[std::mem::replace(&mut self.taken, end)..end];
        if keys.len() > 1 {
            keys.sort_unstable();
        }
        let messages = Group {
            keys,
            places: *places,
            sorts,
            items: self.items,
            base: self.base,
        };
        Some((group as u32, messages))
    }

    /// a group that has no messages, for what a node has kept
    pub fn no_group(&mut self) -> Group<'_, M> {
        Group {
            keys: &mut [],
            places: 0,
            sorts: &[],
            items: self.items,
            base: self.base,
        }
    }

    /// nothing is left that is due
    pub(super) fn is_empty(&self) -> bool {
        self.taken == self.count && self.next_input() == Time::MAX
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
        if let Some(checksums) = checksums {
            self.sort();
            let places = (0..self.items.len()).filter_map(|nth| self.place(nth));
            let messages = places.map(|place| self.items[place].at(self.base));
            let mut messages = messages.peekable();
            for (time, input) in self.inputs.iter().take(due) {
                while let Some(item) = messages.next_if(|item| item.time.as_ps() < *time) {
                    checksums.message(place, &item, bodies);
                }
                checksums.input(place, *time, input);
            }
            messages.for_each(|item| checksums.message(place, &item, bodies));
        }
        let last = (self.items.iter()).fold(0, |last, item| last.max(item.after));
        let last = match self.items.is_empty() {
            true => input,
            false => input.max(self.base + u64::from(last)),
        };
        ((due + self.items.len()) as u64, last)
    }
}

/// `ties`: for times that count from the base. `edge`: what the number of an edge counts in a key
#[inline(always)]
fn key<M>(ties: Ties, edge: u64, place: u64, item: &Item<M>) -> u64 {
    let draw = ties.draw(item.after.into(), item.from);
    u64::from(item.after) << 32 | draw | (u64::from(item.from.0) * edge + place)
}
