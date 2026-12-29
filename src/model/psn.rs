//! the packet sequence numbers one end of a connection has seen, a bit each

use std::collections::VecDeque;

/// PSNs, which fill up from below: all before `next`, and some after it
#[derive(Clone, Default, Debug)]
pub struct PsnSet {
    next: u32,
    /// bit `b`: PSN `64 * (next / 64) + b`. the others go to the heap, and a set seldom has any
    first: u64,
    /// the words after it. the last is not zero
    others: VecDeque<u64>,
}

impl PsnSet {
    /// the lowest PSN not in the set
    pub fn next(&self) -> u32 {
        self.next
    }

    /// PSNs `64 * at` to `64 * at + 63`, lowest bit first
    pub fn word(&self, at: u32) -> u64 {
        match at.checked_sub(self.next / 64) {
            None => u64::MAX,
            Some(0) => self.first,
            Some(above) => (self.others.get(above as usize - 1)).map_or(0, |word| *word),
        }
    }

    pub fn has(&self, psn: u32) -> bool {
        self.word(psn / 64) >> (psn % 64) & 1 == 1
    }

    /// false if it was in the set
    pub fn insert(&mut self, psn: u32) -> bool {
        if self.has(psn) {
            return false;
        }
        let above = (psn / 64 - self.next / 64) as usize;
        if above == 0 {
            self.first |= 1 << (psn % 64);
        } else {
            if self.others.len() < above {
                self.others.resize(above, 0);
            }
            self.others[above - 1] |= 1 << (psn % 64);
        }
        if psn == self.next {
            while self.first == u64::MAX {
                self.first = self.others.pop_front().unwrap_or(0);
                self.next = (self.next / 64 + 1) * 64;
            }
            self.next = self.next / 64 * 64 + self.first.trailing_ones();
        }
        true
    }

    /// the first PSN from `from` on that is not in the set, or, with none below `end`, the
    /// lowest
    pub fn missing(&self, from: u32, end: u32) -> u32 {
        let from = from.max(self.next);
        (from..end).find(|psn| !self.has(*psn)).unwrap_or(self.next)
    }

    /// one past the highest PSN in the set
    pub fn end(&self) -> u32 {
        let last = self.others.back().unwrap_or(&self.first);
        self.last_word() * 64 + u64::BITS - last.leading_zeros()
    }

    /// the word with the highest PSN in the set
    pub fn last_word(&self) -> u32 {
        self.next / 64 + self.others.len() as u32
    }

    /// a PSN is missing below the highest
    pub fn has_gaps(&self) -> bool {
        !self.others.is_empty() || self.first & (self.first + 1) != 0
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Random;
    use std::collections::BTreeSet;

    /// against a plain set, with 300 PSNs in random order, each offered twice
    #[test]
    fn it_is_the_set_of_what_was_inserted() {
        for seed in 0..20 {
            let mut random = Random::new(seed, 0, 0);
            let mut psns: Vec<u32> = (0..300).chain(0..300).collect();
            for left in (1..psns.len()).rev() {
                psns.swap(left, random.below(left as u64 + 1) as usize);
            }
            let (mut set, mut plain) = (PsnSet::default(), BTreeSet::new());
            for psn in psns {
                assert_eq!(set.insert(psn), plain.insert(psn));
                let next = (0..).find(|psn| !plain.contains(psn)).unwrap();
                let highest = *plain.last().unwrap();
                assert_eq!(set.next(), next);
                assert_eq!(set.has_gaps(), highest > next);
                assert_eq!(set.end(), highest + 1);
                assert_eq!(set.last_word(), highest.max(next) / 64);
                assert!((0..400).all(|psn| set.has(psn) == plain.contains(&psn)));
                let from = random.below(300) as u32;
                let missing = (from..300).chain(0..).find(|psn| !plain.contains(psn));
                assert_eq!(Some(set.missing(from, 300)), missing);
            }
        }
    }
}
