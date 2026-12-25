//! which nodes advance together. each partition runs one lookahead on its own: the
//! least delay of an edge between partitions. two rules say which edges never lie between partitions:
//! the one edge pair of a node with a single neighbour, since every event of that
//! node comes from or goes to the neighbour; and an edge shorter than half the
//! median, since it would shorten the lookahead of every partition

use super::inputs::Sealed;
use super::node::Node;
use std::cmp::Reverse;

pub(super) struct Partitions {
    /// per node
    pub(super) partition_of: Vec<u32>,
    /// partitions of thread `t`: `first[t]..first[t + 1]`
    pub(super) first: Vec<usize>,
    /// least delay of an edge between partitions
    pub(super) lookahead: u64,
}

/// groups the nodes into partitions, then deals the partitions to `threads`
pub(super) fn plan<N: Node>(sealed: &Sealed<N>, threads: usize) -> Partitions {
    let nodes = sealed.nodes.len();
    let edges = || {
        let from = (0..nodes).flat_map(|node| {
            let count = sealed.first[node + 1] - sealed.first[node];
            std::iter::repeat_n(node as u32, count as usize)
        });
        from.zip(&sealed.edges)
            .map(|(from, edge)| (from, edge.to, edge.minimum))
    };
    let mut delays: Vec<u64> = edges().map(|(_, _, delay)| delay).collect();
    delays.sort_unstable();
    let median = delays.get(delays.len() / 2).copied().unwrap_or(0);

    // the least node of a partition stands for it
    let mut head: Vec<u32> = (0..nodes as u32).collect();
    let mut join = |a: u32, b: u32| {
        let (a, b) = (find(&mut head, a), find(&mut head, b));
        head[a.max(b) as usize] = a.min(b);
    };
    let mut neighbour = vec![Neighbours::None; nodes];
    for (from, to, delay) in edges() {
        neighbour[from as usize].add(from, to);
        neighbour[to as usize].add(to, from);
        if delay.saturating_mul(2) < median {
            join(from, to);
        }
    }
    for (node, neighbour) in (0..).zip(&neighbour) {
        if let Neighbours::One(only) = neighbour {
            join(node, *only);
        }
    }
    let head: Vec<u32> = (0..nodes as u32)
        .map(|node| find(&mut head, node))
        .collect();

    // a node's work comes by its edges
    let mut weight = vec![0u64; nodes];
    for head in &head {
        weight[*head as usize] += 1;
    }
    for (_, to, _) in edges() {
        weight[head[to as usize] as usize] += 1;
    }
    let mut heads: Vec<u32> = (0..nodes as u32)
        .filter(|node| head[*node as usize] == *node)
        .collect();
    // heaviest first, each to the thread with least so far
    heads.sort_by_key(|head| Reverse(weight[*head as usize]));
    let mut load = vec![0u64; threads.clamp(1, heads.len().max(1))];
    let mut thread = vec![0usize; nodes];
    for head in &heads {
        let least = (0..load.len())
            .min_by_key(|thread| load[*thread])
            .unwrap_or(0);
        load[least] += weight[*head as usize];
        thread[*head as usize] = least;
    }
    heads.sort_by_key(|head| (thread[*head as usize], *head));
    let mut number = vec![0u32; nodes];
    let mut first = vec![0; load.len() + 1];
    for (partition, head) in heads.iter().enumerate() {
        number[*head as usize] = partition as u32;
        first[thread[*head as usize] + 1] = partition + 1;
    }
    let partition_of: Vec<u32> = head.iter().map(|head| number[*head as usize]).collect();
    let between =
        edges().filter(|(from, to, _)| partition_of[*from as usize] != partition_of[*to as usize]);
    let lookahead = between.map(|(_, _, delay)| delay).min().unwrap_or(u64::MAX);
    Partitions {
        partition_of,
        first,
        lookahead,
    }
}

/// the other ends of a node's edges
#[derive(Clone, Copy)]
enum Neighbours {
    None,
    One(u32),
    Many,
}

impl Neighbours {
    fn add(&mut self, node: u32, other: u32) {
        *self = match *self {
            _ if other == node => *self,
            Neighbours::None => Neighbours::One(other),
            Neighbours::One(only) if only == other => *self,
            _ => Neighbours::Many,
        };
    }
}

fn find(head: &mut [u32], mut node: u32) -> u32 {
    while head[node as usize] != node {
        head[node as usize] = head[head[node as usize] as usize];
        node = head[node as usize];
    }
    node
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::kernel::{Duration, Incoming, Inputs, NodeId, Outbox, Time};

    struct Still;

    impl Node for Still {
        type Message = ();
        type Timer = ();
        type Input = ();
        type Record = ();
        fn message(&mut self, _: Time, _: Incoming, _: (), _: &mut Outbox<(), (), ()>) {}
        fn timer(&mut self, _: Time, _: (), _: &mut Outbox<(), (), ()>) {}
        fn input(&mut self, _: Time, _: (), _: &mut Outbox<(), (), ()>) {}
    }

    /// edges as (from, to, delay in ps)
    fn planned(nodes: u32, edges: &[(u32, u32, u64)], threads: usize) -> Partitions {
        let mut inputs = Inputs::new();
        for _ in 0..nodes {
            inputs.node(Still).unwrap();
        }
        for (from, to, delay) in edges {
            inputs
                .edge(NodeId(*from), NodeId(*to), Duration::from_ps(*delay))
                .unwrap();
        }
        plan(&inputs.seal(), threads)
    }

    fn both_ways(pairs: &[(u32, u32, u64)]) -> Vec<(u32, u32, u64)> {
        pairs
            .iter()
            .flat_map(|(a, b, delay)| [(*a, *b, *delay), (*b, *a, *delay)])
            .collect()
    }

    #[test]
    fn a_node_with_one_neighbour_joins_it() {
        // a square of 0..4, and 4 hanging off 0 by an edge as long as the rest
        let mut edges = both_ways(&[(0, 1, 50), (1, 2, 50), (2, 3, 50), (3, 0, 50), (0, 4, 50)]);
        // its edge to itself is no neighbour
        edges.push((4, 4, 50));
        let partitions = planned(5, &edges, 1);
        assert_eq!(partitions.partition_of, [0, 1, 2, 3, 0]);
        assert_eq!((partitions.first, partitions.lookahead), (vec![0, 4], 50));
        // two nodes are each the other's one neighbour, self loops or not
        let pair = planned(2, &[(0, 1, 7), (1, 0, 9), (1, 1, 1), (1, 1, 100)], 4);
        assert_eq!(
            (pair.partition_of, pair.first, pair.lookahead),
            (vec![0, 0], vec![0, 1], u64::MAX)
        );
    }

    #[test]
    fn an_edge_under_half_the_median_is_not_cut() {
        // a ring of six: delays 100, but 49 one way between 2 and 3 and 50 between 4 and 5
        let mut edges = both_ways(&[(0, 1, 100), (1, 2, 100), (3, 4, 100), (5, 0, 100)]);
        edges.extend([(2, 3, 49), (3, 2, 100), (4, 5, 50), (5, 4, 100)]);
        let partitions = planned(6, &edges, 1);
        assert_eq!(partitions.partition_of, [0, 1, 2, 2, 3, 4]);
        assert_eq!(partitions.lookahead, 50);
    }

    #[test]
    fn parts_are_dealt_by_weight_and_numbered_by_thread() {
        // a ring of five hubs. hub `h` has `h` leaves: nodes 5.. in order
        let mut pairs: Vec<(u32, u32, u64)> = (0..5).map(|hub| (hub, (hub + 1) % 5, 10)).collect();
        let hub_of = [1, 2, 2, 3, 3, 3, 4, 4, 4, 4];
        pairs.extend((5..).zip(hub_of).map(|(leaf, hub)| (hub, leaf, 10)));
        let partitions = planned(15, &both_ways(&pairs), 2);
        // weights 3, 5, 7, 9, 11: thread 0 takes 11, 5 and 3, thread 1 takes 9 and 7
        let hub_part = [0, 1, 3, 4, 2];
        assert_eq!(partitions.partition_of[..5], hub_part);
        let leaves: Vec<u32> = hub_of.iter().map(|hub| hub_part[*hub as usize]).collect();
        assert_eq!(partitions.partition_of[5..], leaves);
        assert_eq!(
            (partitions.first, partitions.lookahead),
            (vec![0, 3, 5], 10)
        );
        // four nodes alone, three of them with an edge into node 0: what comes in weighs
        let alone = [
            (1, 0, 10),
            (2, 0, 10),
            (3, 0, 10),
            (0, 1, 10),
            (1, 2, 10),
            (2, 3, 10),
            (3, 1, 10),
        ];
        assert_eq!(planned(4, &alone, 2).partition_of, [0, 2, 3, 1]);
        // more threads than partitions: one partition each
        assert_eq!(planned(15, &both_ways(&pairs), 9).first, [0, 1, 2, 3, 4, 5]);
        assert_eq!(planned(0, &[], 3).first, [0, 0]);
    }
}
