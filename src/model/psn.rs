//! the packet sequence numbers one end of a connection has seen, a bit each

use std::collections::VecDeque;

/// PSNs, which fill up from below: all before `next`, and some after it
#[derive(Clone, Default, Debug)]
pub struct PsnSet {
    next: u32,
    /// bit `b` of `words[w]`: PSN `64 * (next / 64 + w) + b`. the last word is not zero
    words: VecDeque<u64>,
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
            Some(above) => self.words.get(above as usize).copied().unwrap_or(0),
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
        if self.words.len() <= above {
            self.words.resize(above + 1, 0);
        }
        self.words[above] |= 1 << (psn % 64);
        if psn == self.next {
            while self.words.front() == Some(&u64::MAX) {
                self.words.pop_front();
                self.next = (self.next / 64 + 1) * 64;
            }
            let ones = (self.words.front()).map_or(0, |word| word.trailing_ones());
            self.next = self.next / 64 * 64 + ones;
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
        match self.words.back() {
            Some(word) => self.last_word() * 64 + word.ilog2() + 1,
            None => self.next,
        }
    }

    /// the word with the highest PSN in the set
    pub fn last_word(&self) -> u32 {
        self.next / 64 + (self.words.len() as u32).saturating_sub(1)
    }

    /// a PSN is missing below the highest
    pub fn has_gaps(&self) -> bool {
        match self.words.front() {
            Some(word) => self.words.len() > 1 || word & (word + 1) != 0,
            None => false,
        }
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
