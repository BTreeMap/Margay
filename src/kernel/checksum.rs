//! hash of the inputs and messages that each node gets, in order. timers and records are not in it.
//! equal checksums: equal sequences, unless 64 bits collide by chance. not for security: who
//! chooses the messages can make two runs agree

use super::inbox::Delivery;
use super::store::Store;
use crate::rapid;
use std::fmt;
use std::hash::{Hash, Hasher};

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct Checksum(pub u64);

impl fmt::Display for Checksum {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        write!(f, "{:016x}", self.0)
    }
}

/// one chain per node: the order across nodes is not part of the result
#[derive(Clone)]
pub(super) struct Checksums {
    chains: Vec<u64>,
    /// for the event being added
    words: [u64; WORDS],
}

/// more than most messages have
const WORDS: usize = 16;

impl Checksums {
    pub(super) fn new(nodes: usize) -> Checksums {
        Checksums {
            chains: vec![0; nodes],
            words: [0; WORDS],
        }
    }

    /// the chain of `node` becomes the hash of the event, with the chain as its seed
    pub(super) fn event<M: Hash>(&mut self, node: usize, time: u64, rank: u32, message: &M) {
        let chain = &mut self.chains[node];
        let mut event = Chain::new(*chain, &mut self.words);
        event.write_u64(time);
        event.write_u32(rank);
        message.hash(&mut event);
        *chain = event.end();
    }

    pub(super) fn input<I: Hash>(&mut self, node: usize, time: u64, input: &I) {
        self.event(node, time, 0, input);
    }

    /// with its body
    pub(super) fn message<M: Hash, B: Hash>(
        &mut self,
        node: usize,
        item: &Delivery<M>,
        bodies: &Store<B>,
    ) {
        let body = item.body.map(|slot| bodies.get(slot));
        self.event(
            node,
            item.time.as_ps(),
            1 + item.from.0,
            &(&item.message, body),
        );
    }

    pub(super) fn chains(&self) -> &[u64] {
        &self.chains
    }

    /// from the chains of all nodes, in order of their ids
    pub(super) fn total(chains: impl IntoIterator<Item = u64>) -> Checksum {
        let chains: Vec<u64> = chains.into_iter().collect();
        Checksum(rapid::hash(&chains, 0))
    }
}

/// what `Hash` writes, one value after the other in as few words as they fit
struct Chain<'a> {
    /// the chain so far
    seed: u64,
    words: &'a mut [u64; WORDS],
    count: usize,
    /// the word to come, and how many of its bits are taken
    word: u64,
    bits: u32,
}

impl Chain<'_> {
    fn new(seed: u64, words: &mut [u64; WORDS]) -> Chain<'_> {
        Chain {
            seed,
            words,
            count: 0,
            word: 0,
            bits: 0,
        }
    }

    #[inline(always)]
    fn add(&mut self, value: u64, bits: u32) {
        if self.bits + bits > u64::BITS {
            self.push();
        }
        self.word |= value << self.bits;
        self.bits += bits;
    }

    #[inline(always)]
    fn push(&mut self) {
        if self.count == WORDS {
            (self.seed, self.count) = (rapid::hash(self.words, self.seed), 0);
        }
        self.words[self.count] = self.word;
        self.count += 1;
        (self.word, self.bits) = (0, 0);
    }

    #[inline(always)]
    fn end(mut self) -> u64 {
        self.push();
        rapid::hash(&self.words[..self.count], self.seed)
    }
}

impl Hasher for Chain<'_> {
    /// for a `Hash` that asks for it. the chain takes `end`
    fn finish(&self) -> u64 {
        let words = rapid::hash(&self.words[..self.count], self.seed);
        rapid::hash(&[self.word], words)
    }

    fn write(&mut self, bytes: &[u8]) {
        for byte in bytes {
            self.add((*byte).into(), u8::BITS);
        }
        self.write_usize(bytes.len());
    }

    #[inline(always)]
    fn write_u8(&mut self, n: u8) {
        self.add(n.into(), u8::BITS);
    }

    #[inline(always)]
    fn write_u16(&mut self, n: u16) {
        self.add(n.into(), u16::BITS);
    }

    #[inline(always)]
    fn write_u32(&mut self, n: u32) {
        self.add(n.into(), u32::BITS);
    }

    #[inline(always)]
    fn write_u64(&mut self, n: u64) {
        self.add(n, u64::BITS);
    }

    fn write_u128(&mut self, n: u128) {
        self.write_u64(n as u64);
        self.write_u64((n >> 64) as u64);
    }

    /// in one byte if it is small, as the number of a variant is
    #[inline(always)]
    fn write_usize(&mut self, n: usize) {
        match n {
            0..0xff => self.write_u8(n as u8),
            _ => {
                self.write_u8(0xff);
                self.write_u64(n as u64);
            }
        }
    }

    #[inline(always)]
    fn write_isize(&mut self, n: isize) {
        self.write_usize(n as usize);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn of(events: &[(usize, u64, u32, u64)]) -> Checksum {
        let mut checksums = Checksums::new(2);
        for (node, time, rank, message) in events {
            checksums.event(*node, *time, *rank, message);
        }
        Checksums::total(checksums.chains().iter().copied())
    }

    #[test]
    fn order_within_a_node_counts() {
        assert_ne!(
            of(&[(0, 5, 1, 7), (0, 5, 2, 7)]),
            of(&[(0, 5, 2, 7), (0, 5, 1, 7)])
        );
    }

    #[test]
    fn order_across_nodes_does_not() {
        assert_eq!(
            of(&[(0, 5, 1, 7), (1, 3, 1, 7)]),
            of(&[(1, 3, 1, 7), (0, 5, 1, 7)])
        );
    }

    #[test]
    fn every_field_counts() {
        let base = of(&[(0, 5, 1, 7)]);
        for other in [(1, 5, 1, 7), (0, 6, 1, 7), (0, 5, 2, 7), (0, 5, 1, 8)] {
            assert_ne!(base, of(&[other]));
        }
    }

    #[test]
    fn bytes_keep_their_length() {
        let hash = |bytes: &[u8]| {
            let mut words = [0; WORDS];
            let mut chain = Chain::new(0, &mut words);
            chain.write(bytes);
            chain.end()
        };
        assert_ne!(hash(&[0; 3]), hash(&[0; 4]));
        assert_ne!(hash(&[7; 300]), hash(&[7; 301]));
    }
}
