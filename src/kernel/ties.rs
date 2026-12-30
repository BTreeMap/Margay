//! the order of messages that reach a node at one time over several edges. packets that arrive in
//! the same picosecond are a little apart in reality, in one order as often as in another. if one
//! edge always went first, one sender into a full queue, where all packets keep the beat of its
//! port, would never lose any and another nearly all.
//!
//! an edge has a code, and the least hash of code and time goes first. cheaper rules are worse:
//! with an XOR of the two, one of 3 edges is first in half of all ties, and an order that is kept
//! for some us lets a sender in a rack lose for several RTTs

use super::node::{InEdge, NodeId};
use crate::rapid;

/// edges that may lead to a node
pub(super) const MOST: u32 = 1 << 16;

/// codes and ranks have the upper 16 bits of 32, and the others are 0
const UPPER: u32 = !(MOST - 1);

/// with these two numbers each of 2 to 17 edges is first about as often as in a true draw, for
/// packets of 64 to 9,216 bytes at 10 Gb/s to 1.6 Tb/s
const TIME: u32 = 0x9E37_79B1;
/// odd: two codes that differ have ranks that differ
const RANK: u32 = 0xD36D;

/// of the edges to one node
#[derive(Clone, Copy)]
pub(super) struct Codes {
    /// the bits that their numbers take
    numbers: u32,
}

impl Codes {
    pub(super) fn new(edges: u32) -> Codes {
        Codes {
            numbers: edges.next_power_of_two() - 1,
        }
    }

    /// the number of the edge, and random bits above it
    pub(super) fn code(self, seed: u64, node: NodeId, edge: InEdge) -> u32 {
        let random = rapid::hash(&[node.0.into(), edge.0.into()], seed) as u32;
        (random & !self.numbers | edge.0) << 16
    }

    #[inline(always)]
    pub(super) fn edge(self, code: u32) -> InEdge {
        InEdge(code >> 16 & self.numbers)
    }
}

/// what comes at `time`, in ps, over the edge with `code`: the least goes first
#[inline(always)]
pub(super) fn rank(time: u32, code: u32) -> u32 {
    (time.wrapping_mul(TIME) & UPPER ^ code).wrapping_mul(RANK)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn no_two_edges_have_the_same_rank() {
        for time in [0, 1, 0x1234_5678, u32::MAX] {
            let mut ranks: Vec<u32> = (0..MOST).map(|code| rank(time, code << 16)).collect();
            assert!(ranks.iter().all(|rank| rank & !UPPER == 0));
            ranks.sort_unstable();
            ranks.dedup();
            assert_eq!(ranks.len(), MOST as usize);
        }
    }

    #[test]
    fn a_code_says_its_edge() {
        for edges in [1, 2, 3, 64, 65, MOST - 1, MOST] {
            let codes = Codes::new(edges);
            for edge in [0, 1, edges / 2, edges - 1]
                .into_iter()
                .filter(|edge| *edge < edges)
            {
                let code = codes.code(7, NodeId(3), InEdge(edge));
                assert_eq!((codes.edge(code), code & !UPPER), (InEdge(edge), 0));
            }
        }
    }
}
