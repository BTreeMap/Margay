//! hash of the events each node receives, in order. equal checksums: equal sequences,
//! unless 64 bits collide by chance. not for security: who chooses the events can make
//! two runs agree

use crate::rapid;
use std::fmt;
use std::hash::{Hash, Hasher};

/// checksum of a run so far
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct Checksum(pub u64);

impl fmt::Display for Checksum {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        write!(f, "{:016x}", self.0)
    }
}

/// one chain per node: the order across nodes is not part of the result
pub(super) struct Checksums {
    chains: Vec<u64>,
    /// the words of the event being added
    words: Vec<u64>,
}

impl Checksums {
    pub(super) fn new(nodes: usize) -> Checksums {
        Checksums {
            chains: vec![0; nodes],
            words: Vec::new(),
        }
    }

    /// the chain of `node` becomes the hash of the event, with the chain as its seed
    pub(super) fn event<M: Hash>(&mut self, node: usize, time: u64, rank: u32, message: &M) {
        self.words.clear();
        let mut event = Chain(&mut self.words);
        event.write_u64(time);
        event.write_u32(rank);
        message.hash(&mut event);
        self.chains[node] = rapid::hash(&self.words, self.chains[node]);
    }

    /// the chain of each node, in order
    pub(super) fn chains(&self) -> &[u64] {
        &self.chains
    }

    /// the checksum of a run from the chains of its nodes, in order of their ids
    pub(super) fn total(chains: impl IntoIterator<Item = u64>) -> Checksum {
        let chains: Vec<u64> = chains.into_iter().collect();
        Checksum(rapid::hash(&chains, 0))
    }
}

/// what `Hash` writes, as words
struct Chain<'a>(&'a mut Vec<u64>);

impl Chain<'_> {
    fn word(&mut self, word: u64) {
        self.0.push(word);
    }
}

impl Hasher for Chain<'_> {
    fn finish(&self) -> u64 {
        rapid::hash(self.0, 0)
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
        let (mut short, mut long) = (Vec::new(), Vec::new());
        Chain(&mut short).write(&[0; 3]);
        Chain(&mut long).write(&[0; 4]);
        assert_ne!(short, long);
    }
}
