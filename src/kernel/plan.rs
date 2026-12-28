//! how `Parallel` goes through the nodes. a pass takes every node one step further in time,
//! and some run ahead of others: each by its reach, the minimum delay on a path to it from the
//! nodes that few others send to, which in a network are the hosts. so an edge never takes
//! longer to cross than its far end is ahead of its near end. if the far end is ahead at all
//! the pass visits it later, and a message can be for the same pass. an edge back is for a
//! later one. the least that any of those has to spare is the step: in a network the way from
//! a host to its switch and back. (Lubachevsky's bounded lag, 1989, and Ayani's distance
//! between objects, 1989, bound a node by such distances too.)
//! the order of a pass keeps a node close to what it hears from: a switch follows its hosts

use super::bounds::{self, Visit};
use super::inputs::Sealed;
use super::node::Node;
use std::cmp::Reverse;
use std::collections::{BTreeMap, BinaryHeap};

pub(super) struct Plan {
    /// per node
    pub(super) visits: Vec<Visit>,
    /// parts of a pass between which threads exchange messages
    pub(super) phases: usize,
    pub(super) step: u64,
    /// per node: how many passes after the one that sends it a message is for, at most, if it
    /// takes no longer than its edge says
    pub(super) ahead: Vec<u64>,
    /// per node: its thread, and its place among the nodes of the thread. a thread visits
    /// the nodes of a phase in the order of their places
    pub(super) home: Vec<(u32, u32)>,
}

impl Plan {
    /// whether no message can come late for its node, over any edge
    pub(super) fn is_safe<N: Node>(&self, sealed: &Sealed<N>) -> bool {
        let is_safe = |from: usize, to: usize, delay| {
            let (visit, next) = (self.visits[from], self.visits[to]);
            let ((thread, place), (other, later)) = (self.home[from], self.home[to]);
            // threads hand over what they send at the end of a phase
            let after = visit.phase < next.phase
                || visit.phase == next.phase && thread == other && place < later;
            bounds::is_safe(self.step, visit, next, delay, after)
        };
        (0..sealed.nodes.len()).all(|from| {
            let mut edges = sealed.from(from as u32).iter();
            edges.all(|edge| is_safe(from, edge.to as usize, edge.minimum))
        })
    }
}

pub(super) fn plan<N: Node>(sealed: &Sealed<N>, threads: usize) -> Plan {
    let nodes = sealed.nodes.len();
    let mut graph = Graph {
        sealed,
        reach: Vec::new(),
        order: (0..nodes as u32).collect(),
    };
    graph.measure();
    let cluster = graph.clusters();
    let turns = graph.turns(&cluster);
    let thread = graph.threads(&cluster, threads);
    let (mut phase, mut home, mut places) =
        (vec![0u32; nodes], vec![(0, 0); nodes], vec![0; threads]);
    for node in &turns {
        let at = *node as usize;
        for to in graph.ahead(*node) {
            let later = phase[at] + u32::from(thread[at] != thread[to]);
            phase[to] = phase[to].max(later);
        }
        let place = &mut places[thread[at] as usize];
        home[at] = (thread[at], *place);
        *place += 1;
    }
    let step = graph.step();
    let mut ahead = vec![0; nodes];
    for (from, reach) in (0..).zip(&graph.reach) {
        for edge in sealed.from(from) {
            let to = edge.to as usize;
            let time = edge.minimum.saturating_add(*reach);
            ahead[to] = (time.saturating_sub(graph.reach[to]) / step + 1).max(ahead[to]);
        }
    }
    let farthest = graph.reach.iter().max().copied().unwrap_or(0);
    let visit = |(phase, reach): (u32, &u64)| Visit {
        phase,
        lag: farthest - reach,
    };
    Plan {
        phases: phase.iter().max().map_or(1, |last| *last as usize + 1),
        step,
        ahead,
        visits: phase.into_iter().zip(&graph.reach).map(visit).collect(),
        home,
    }
}

struct Graph<'a, N: Node> {
    sealed: &'a Sealed<N>,
    reach: Vec<u64>,
    /// nodes, those that run further later
    order: Vec<u32>,
}

/// a node that hears from several clusters alike
const SHARED: u32 = u32::MAX;

impl<N: Node> Graph<'_, N> {
    /// the shortest paths from the nodes with the fewest incoming edges, or from one of them if
    /// some are next to each other. and from one more of those that are left as long as some are
    /// not on any
    fn measure(&mut self) {
        let fan_in = &self.sealed.fan_in;
        let mut fewest = self.order.clone();
        fewest.sort_by_key(|node| fan_in[*node as usize]);
        let least = fewest.first().map(|node| fan_in[*node as usize]);
        let is_first = |node: u32| Some(fan_in[node as usize]) == least;
        let mut edges = (fewest.iter().take_while(|node| is_first(**node)))
            .flat_map(|node| self.sealed.from(*node));
        let apart = !edges.any(|edge| is_first(edge.to));
        self.reach = vec![u64::MAX; fewest.len()];
        let mut from = BinaryHeap::new();
        for node in fewest {
            if !apart || !is_first(node) {
                self.spread(&mut from);
            }
            if self.reach[node as usize] == u64::MAX {
                self.reach[node as usize] = 0;
                from.push(Reverse((0, node)));
            }
        }
        self.spread(&mut from);
        let reach = &self.reach;
        self.order
            .sort_by_key(|node| (reach[*node as usize], *node));
    }

    fn spread(&mut self, from: &mut BinaryHeap<Reverse<(u64, u32)>>) {
        while let Some(Reverse((so_far, node))) = from.pop() {
            if so_far > self.reach[node as usize] {
                continue;
            }
            for edge in self.sealed.from(node) {
                let further = so_far.saturating_add(edge.minimum);
                let reach = &mut self.reach[edge.to as usize];
                if further < *reach {
                    *reach = further;
                    from.push(Reverse((further, edge.to)));
                }
            }
        }
    }

    /// whether a pass visits `to` after `from`
    fn is_ahead(&self, from: u32, to: u32) -> bool {
        (self.reach[from as usize], from) < (self.reach[to as usize], to)
    }

    /// the nodes that `node` leads to and that a pass visits after it
    fn ahead(&self, node: u32) -> impl Iterator<Item = usize> {
        let edges = self.sealed.from(node).iter().map(|edge| edge.to);
        (edges.filter(move |to| self.is_ahead(node, *to))).map(|to| to as usize)
    }

    /// where no edge leads back a pass could run to the end, and would hold all that nodes
    /// send until then: it goes 64 of the longest edges far
    fn step(&self) -> u64 {
        let (mut step, mut longest) = (u64::MAX, 0);
        for node in &self.order {
            for edge in self.sealed.from(*node) {
                longest = edge.minimum.max(longest);
                if !self.is_ahead(*node, edge.to) {
                    let lead = self.reach[*node as usize] - self.reach[edge.to as usize];
                    step = step.min(edge.minimum.saturating_add(lead));
                }
            }
        }
        match longest {
            0 => step,
            _ => step.min(longest.saturating_mul(64)),
        }
    }

    /// nodes to visit together: those that hear from none before them and send to the same
    /// first node, and what hears from one cluster alone
    fn clusters(&self) -> Vec<u32> {
        const NONE: u32 = u32::MAX - 1;
        let mut cluster = vec![NONE; self.order.len()];
        let mut first = BTreeMap::new();
        for node in &self.order {
            let at = *node as usize;
            if cluster[at] == NONE {
                let to = self.sealed.from(*node).first().map(|edge| edge.to);
                let next = first.len() as u32;
                cluster[at] = *first.entry(to).or_insert(next);
            }
            for to in self.ahead(*node) {
                cluster[to] = match cluster[to] {
                    NONE => cluster[at],
                    other if other == cluster[at] => other,
                    _ => SHARED,
                };
            }
        }
        cluster
    }

    /// an order for a pass: cluster by cluster as far as it goes
    fn turns(&self, cluster: &[u32]) -> Vec<u32> {
        let mut left = vec![0u32; self.order.len()];
        for node in &self.order {
            self.ahead(*node).for_each(|to| left[to] += 1);
        }
        let key = |node: usize| Reverse((cluster[node], self.reach[node], node as u32));
        let mut ready: BinaryHeap<_> = (0..left.len())
            .filter(|node| left[*node] == 0)
            .map(key)
            .collect();
        let mut turns = Vec::with_capacity(left.len());
        while let Some(Reverse((.., node))) = ready.pop() {
            turns.push(node);
            for to in self.ahead(node) {
                left[to] -= 1;
                if left[to] == 0 {
                    ready.push(key(to));
                }
            }
        }
        turns
    }

    /// a thread for each node: one for all of a cluster, if no cluster has much more than the
    /// share of a thread. the nodes of no cluster, and otherwise all, go to the threads by
    /// their distance from the first nodes, so that every phase has work for each
    fn threads(&self, cluster: &[u32], threads: usize) -> Vec<u32> {
        let weight = |node: usize| 1 + self.sealed.from(node as u32).len() as u64;
        let share = |before: u64, weight: u64, total: u64| {
            let middle = u128::from(before) + u128::from(weight / 2);
            (middle * threads as u128 / u128::from(total)) as u32
        };
        let mut weights = BTreeMap::new();
        for (node, cluster) in (cluster.iter().enumerate()).filter(|(_, at)| **at != SHARED) {
            *weights.entry(*cluster).or_insert(0) += weight(node);
        }
        let total: u64 = weights.values().sum();
        let most = weights.values().max().copied().unwrap_or(0);
        let whole = 2 * most * threads as u64 <= 3 * total;
        let mut before = 0;
        for weight in weights.values_mut() {
            let thread = share(before, *weight, total);
            before += *weight;
            *weight = u64::from(thread);
        }
        // hops from the first nodes, the most there are
        let mut depth = vec![0u32; cluster.len()];
        for node in &self.order {
            let next = depth[*node as usize] + 1;
            self.ahead(*node)
                .for_each(|to| depth[to] = depth[to].max(next));
        }
        let alone = |node: usize| !whole || cluster[node] == SHARED;
        let mut totals = BTreeMap::new();
        for node in (0..cluster.len()).filter(|node| alone(*node)) {
            *totals.entry(depth[node]).or_insert(0) += weight(node);
        }
        let mut before = BTreeMap::new();
        let thread = |node: usize| {
            if !alone(node) {
                return weights[&cluster[node]] as u32;
            }
            let before = before.entry(depth[node]).or_insert(0);
            let thread = share(*before, weight(node), totals[&depth[node]]);
            *before += weight(node);
            thread
        };
        (0..cluster.len()).map(thread).collect()
    }
}
