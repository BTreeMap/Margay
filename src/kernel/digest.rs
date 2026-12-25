//! hash of the events each node receives, in order.
//! equal digests: equal sequences, unless 64 bits collide

use std::fmt;
use std::hash::{Hash, Hasher};

/// digest of a run so far
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct Digest(pub u64);

impl fmt::Display for Digest {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        write!(f, "{:016x}", self.0)
    }
}

/// one chain per node: the order across nodes is not part of the result
pub(super) struct Digests(Vec<u64>);

impl Digests {
    pub(super) fn new(nodes: usize) -> Digests {
        Digests(vec![0; nodes])
    }

    pub(super) fn event<M: Hash>(&mut self, node: usize, time: u64, rank: u32, message: &M) {
        let mut chain = Chain(self.0[node]);
        chain.write_u64(time);
        chain.write_u32(rank);
        message.hash(&mut chain);
        self.0[node] = chain.0;
    }

    /// the chain of each node, in order
    pub(super) fn chains(&self) -> &[u64] {
        &self.0
    }

    /// the digest of a run from the chains of its nodes, in order of their ids
    pub(super) fn total(chains: impl IntoIterator<Item = u64>) -> Digest {
        let mut chain = Chain(0);
        for node in chains {
            chain.write_u64(node);
        }
        Digest(chain.0)
    }
}

struct Chain(u64);

impl Chain {
    /// splitmix64 step: a bijection of the state for each word
    fn word(&mut self, word: u64) {
        let mut x = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15) ^ word;
        x = (x ^ (x >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        x = (x ^ (x >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        self.0 = x ^ (x >> 31);
    }
}

impl Hasher for Chain {
    fn finish(&self) -> u64 {
        self.0
    }

    fn write(&mut self, bytes: &[u8]) {
        let (words, rest) = bytes.as_chunks();
        for word in words {
            self.word(u64::from_le_bytes(*word));
        }
        if !rest.is_empty() {
            let mut last = [0; 8];
            last[..rest.len()].copy_from_slice(rest);
            self.word(u64::from_le_bytes(last));
        }
        self.word(bytes.len() as u64);
    }

    fn write_u8(&mut self, n: u8) {
        self.word(n.into());
    }

    fn write_u16(&mut self, n: u16) {
        self.word(n.into());
    }

    fn write_u32(&mut self, n: u32) {
        self.word(n.into());
    }

    fn write_u64(&mut self, n: u64) {
        self.word(n);
    }

    fn write_u128(&mut self, n: u128) {
        self.word(n as u64);
        self.word((n >> 64) as u64);
    }

    fn write_usize(&mut self, n: usize) {
        self.word(n as u64);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn of(events: &[(usize, u64, u32, u64)]) -> Digest {
        let mut digests = Digests::new(2);
        for (node, time, rank, message) in events {
            digests.event(*node, *time, *rank, message);
        }
        Digests::total(digests.chains().iter().copied())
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
        let (mut short, mut long) = (Chain(0), Chain(0));
        short.write(&[0; 3]);
        long.write(&[0; 4]);
        assert_ne!(short.0, long.0);
    }
}
