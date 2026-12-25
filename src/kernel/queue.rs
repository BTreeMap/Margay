//! pending events, least first. a run never adds an event earlier than the
//! last it took, so no comparison tree is needed: an event waits in the slot
//! named by the highest digit of its time that differs from `base`, and moves
//! to a lower level when `base` reaches that digit. cost per event is the
//! same at a thousand pending events and at ten million

use std::mem;

/// bits per digit: a level is 64 slots and one word says which hold events
const DIGIT: u32 = 6;
const SLOTS: usize = 1 << DIGIT;
const LEVELS: usize = u64::BITS.div_ceil(DIGIT) as usize;

/// place of an event in the order of a run
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
pub(super) struct Key {
    pub(super) time: u64,
    /// node, then rank of the source
    pub(super) place: u64,
    /// among sends from one source
    pub(super) seq: u64,
}

pub(super) struct Queue<M> {
    /// no pending event is earlier. in each slot of level 0, one time
    base: u64,
    /// per level, a bit per slot that holds events
    held: [u64; LEVELS],
    slots: Vec<Vec<(Key, M)>>,
    /// per level, emptied slots: their memory serves the next slot filled there
    spare: [Vec<Vec<(Key, M)>>; LEVELS],
}

impl<M> Queue<M> {
    pub(super) fn new() -> Queue<M> {
        Queue {
            base: 0,
            held: [0; LEVELS],
            slots: (0..LEVELS * SLOTS).map(|_| Vec::new()).collect(),
            spare: [const { Vec::new() }; LEVELS],
        }
    }

    /// `key.time` no earlier than the last time taken
    pub(super) fn push(&mut self, key: Key, message: M) {
        debug_assert!(key.time >= self.base);
        let level = match key.time ^ self.base {
            0 => 0,
            differs => differs.ilog2() / DIGIT,
        };
        let slot = (key.time >> (level * DIGIT)) as usize % SLOTS;
        self.held[level as usize] |= 1 << slot;
        let held = &mut self.slots[level as usize * SLOTS + slot];
        if held.capacity() == 0 {
            *held = self.spare[level as usize].pop().unwrap_or_default();
        }
        held.push((key, message));
    }

    /// moves the least events to level 0. to call after pushes, before `next`
    pub(super) fn settle(&mut self) {
        while self.held[0] == 0 {
            let Some(level) = self.held.iter().position(|held| *held != 0) else {
                return;
            };
            let slot = self.held[level].trailing_zeros() as usize;
            self.held[level] &= !(1 << slot);
            let mut moved = mem::take(&mut self.slots[level * SLOTS + slot]);
            self.base = moved
                .iter()
                .map(|(key, _)| key.time)
                .min()
                .unwrap_or(self.base);
            // each differs from the new base in a lower digit: none comes back here
            for (key, message) in moved.drain(..) {
                self.push(key, message);
            }
            self.spare[level].push(moved);
        }
    }

    /// time of the least event
    pub(super) fn next(&self) -> Option<u64> {
        match self.held[0] {
            0 => None,
            held => Some(self.base - self.base % SLOTS as u64 + u64::from(held.trailing_zeros())),
        }
    }

    /// swaps every event of the least time into `batch`, in order. `batch` comes empty
    pub(super) fn take(&mut self, batch: &mut Vec<(Key, M)>) {
        let Some(time) = self.next() else {
            return;
        };
        let slot = self.held[0].trailing_zeros() as usize;
        self.held[0] &= !(1 << slot);
        self.base = time;
        mem::swap(batch, &mut self.slots[slot]);
        batch.sort_unstable_by_key(|(key, _)| (key.place, key.seq));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cmp::Reverse;
    use std::collections::BinaryHeap;

    fn random(state: &mut u64) -> u64 {
        *state = state.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut x = *state;
        x = (x ^ (x >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        x = (x ^ (x >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        x ^ (x >> 31)
    }

    /// against a binary heap: pushes ahead of the time taken, delays of every size
    #[test]
    fn gives_what_a_heap_gives() {
        for seed in 0..50 {
            let mut dice = seed;
            let (mut queue, mut heap) = (Queue::new(), BinaryHeap::new());
            let (mut batch, mut seq) = (Vec::new(), 0);
            let mut add =
                |queue: &mut Queue<u64>, heap: &mut BinaryHeap<_>, now: u64, dice: &mut u64| {
                    let ahead = (random(dice) >> (random(dice) % 64)).max(1);
                    let Some(time) = now.checked_add(ahead) else {
                        return;
                    };
                    seq += 1;
                    let key = Key {
                        time,
                        place: random(dice) % 4,
                        seq,
                    };
                    queue.push(key, seq);
                    heap.push(Reverse((key, seq)));
                };
            for _ in 0..1 + seed * 7 {
                add(&mut queue, &mut heap, 0, &mut dice);
            }
            let mut taken = 0;
            queue.settle();
            while let Some(time) = queue.next() {
                assert_eq!(Some(time), heap.peek().map(|Reverse((key, _))| key.time));
                queue.take(&mut batch);
                for (key, message) in batch.drain(..) {
                    assert_eq!(heap.pop(), Some(Reverse((key, message))));
                    taken += 1;
                    for _ in 0..random(&mut dice) % 3 * u64::from(taken < 20_000) {
                        add(&mut queue, &mut heap, time, &mut dice);
                    }
                }
                queue.settle();
            }
            assert!(heap.is_empty());
        }
    }

    #[test]
    fn takes_the_first_and_the_last_instant() {
        let mut queue = Queue::new();
        let mut batch = Vec::new();
        for time in [u64::MAX, 0, u64::MAX, 1 << 63, 0] {
            queue.push(
                Key {
                    time,
                    place: 0,
                    seq: time,
                },
                (),
            );
        }
        let mut times = Vec::new();
        queue.settle();
        while queue.next().is_some() {
            queue.take(&mut batch);
            times.extend(batch.drain(..).map(|(key, _)| key.time));
            queue.settle();
        }
        assert_eq!(times, [0, 0, 1 << 63, u64::MAX, u64::MAX]);
    }
}
