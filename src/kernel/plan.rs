//! how `Parallel` goes through the nodes. some nodes are chosen to begin, enough of them
//! that every cycle goes through one: in a network, the hosts. once those have run to some
//! time, any other node can run further by its reach, the minimum delay on a path to it from
//! them, and they can then run further by the step, the minimum delay on a path back to one
//! of them. (Lubachevsky's bounded lag, 1989, and Ayani's distance between objects, 1989,
//! bound a node by such distances too.)
//! a pass takes every node one step further, in an order that keeps a node close to what it
//! hears from: for the switch of some hosts, what comes down to it, the hosts, and what
//! leaves for elsewhere. so the packets that come down are a step behind in each pass

use super::inputs::{Edge, Sealed};
use super::node::Node;
use std::cmp::Reverse;
use std::collections::{BTreeMap, BinaryHeap};

pub(super) struct Plan {
    /// per node
    pub(super) visits: Vec<Visit>,
    /// parts of a pass between which threads exchange messages
    pub(super) phases: usize,
    pub(super) step: u64,
    /// per node: its thread, and its place among the nodes of the thread. a thread visits
    /// the nodes of a phase in the order of their places
    pub(super) home: Vec<(u32, u32)>,
}

/// when in a pass a node is visited, and how far it runs
#[derive(Clone, Copy)]
pub(super) struct Visit {
    pub(super) phase: u32,
    /// it is a step behind the nodes that begin
    pub(super) late: bool,
    pub(super) reach: u64,
}

pub(super) fn plan<N: Node>(sealed: &Sealed<N>, threads: usize) -> Plan {
    let graph = Graph::new(sealed);
    let Distances {
        reach,
        step,
        late,
        cluster,
    } = graph.distances();
    let turns = graph.turns(&late, &cluster);
    let thread = graph.threads(&turns, &cluster, threads);
    let mut phase = vec![0u32; turns.len()];
    let mut home = vec![(0, 0); turns.len()];
    let mut places = vec![0u32; threads];
    for node in &turns {
        let at = *node as usize;
        graph.before(*node, &late, |to| {
            let later = phase[at] + u32::from(thread[at] != thread[to]);
            phase[to] = phase[to].max(later);
        });
        let place = &mut places[thread[at] as usize];
        home[at] = (thread[at], *place);
        *place += 1;
    }
    let visit = |((phase, late), reach)| Visit { phase, late, reach };
    Plan {
        phases: phase.iter().max().map_or(1, |last| *last as usize + 1),
        visits: phase.into_iter().zip(late).zip(reach).map(visit).collect(),
        step,
        home,
    }
}

struct Graph<'a, N: Node> {
    sealed: &'a Sealed<N>,
    /// in an order in which every edge leads forward, except to a node that begins
    order: Vec<u32>,
    begins: Vec<bool>,
}

struct Distances {
    reach: Vec<u64>,
    step: u64,
    late: Vec<bool>,
    /// nodes to visit together: those that begin and send to the same first node, and what
    /// is nearest to them
    cluster: Vec<u32>,
}

fn to(edge: &Edge) -> std::ops::Range<usize> {
    edge.to as usize..(edge.to + edge.count) as usize
}

impl<'a, N: Node> Graph<'a, N> {
    /// takes each node once all that lead to it are taken. where there is none, because all
    /// that are left are on cycles or behind them, the one with the fewest incoming edges
    /// begins. in a network that is a host: of those with equally many the last
    fn new(sealed: &'a Sealed<N>) -> Graph<'a, N> {
        let nodes = sealed.nodes.len();
        let mut left = vec![0u32; nodes];
        for edge in &sealed.edges {
            left[to(edge)].iter_mut().for_each(|left| *left += 1);
        }
        let mut fewest: Vec<u32> = (0..nodes as u32).collect();
        fewest.sort_by_key(|node| (left[*node as usize], Reverse(*node)));
        let mut fewest = fewest.into_iter();
        let (mut begins, mut taken) = (vec![false; nodes], vec![false; nodes]);
        let mut order = Vec::with_capacity(nodes);
        let mut ready = 0;
        loop {
            if ready == order.len() {
                let Some(node) = fewest.find(|node| !taken[*node as usize]) else {
                    break;
                };
                (begins[node as usize], taken[node as usize]) = (true, true);
                order.push(node);
            }
            let node = order[ready];
            ready += 1;
            for to in sealed.from(node).iter().flat_map(to) {
                left[to] -= 1;
                if left[to] == 0 && !taken[to] {
                    taken[to] = true;
                    order.push(to as u32);
                }
            }
        }
        Graph {
            sealed,
            order,
            begins,
        }
    }

    fn distances(&self) -> Distances {
        let nodes = self.order.len();
        let mut clusters = BTreeMap::new();
        let mut cluster = vec![0u32; nodes];
        for node in (0..nodes as u32).filter(|node| self.begins[*node as usize]) {
            let first = self.sealed.from(node).first().map(|edge| edge.to);
            let next = clusters.len() as u32;
            cluster[node as usize] = *clusters.entry(first).or_insert(next);
        }
        // from the nodes that begin: delay, and hops with the cluster of the nearest
        let mut reach: Vec<u64> = (self.begins.iter())
            .map(|begins| if *begins { 0 } else { u64::MAX })
            .collect();
        let mut away: Vec<(u32, u32)> = (self.begins.iter().zip(&cluster))
            .map(|(begins, cluster)| (if *begins { 0 } else { u32::MAX }, *cluster))
            .collect();
        let mut step = u64::MAX;
        for node in &self.order {
            let (so_far, (hops, near)) = (reach[*node as usize], away[*node as usize]);
            for edge in self.sealed.from(*node) {
                let further = so_far.saturating_add(edge.minimum);
                for to in to(edge) {
                    if self.begins[to] {
                        step = step.min(further);
                    } else {
                        reach[to] = reach[to].min(further);
                        away[to] = away[to].min((hops + 1, near));
                    }
                }
            }
        }
        // hops to the nearest that begins, with its cluster
        let mut toward = vec![(u32::MAX, 0); nodes];
        for node in self.order.iter().rev() {
            let edges = self.sealed.from(*node).iter();
            let nearest = edges.flat_map(to).map(|to| match self.begins[to] {
                true => (1, cluster[to]),
                false => (toward[to].0.saturating_add(1), toward[to].1),
            });
            toward[*node as usize] = nearest.min().unwrap_or((u32::MAX, 0));
        }
        let mut late = vec![false; nodes];
        for node in &self.order {
            let at = *node as usize;
            if self.begins[at] {
                continue;
            }
            late[at] |= toward[at].0 < u32::MAX && toward[at].0 <= away[at].0;
            cluster[at] = if late[at] { toward[at].1 } else { away[at].1 };
            if late[at] {
                for to in self.sealed.from(*node).iter().flat_map(to) {
                    late[to] |= !self.begins[to];
                }
            }
        }
        Distances {
            reach,
            step: self.no_further(step),
            late,
            cluster,
        }
    }

    /// where no edge leads back a pass could run to the end, and would hold all that nodes
    /// send until then: it goes 64 of the longest edges far
    fn no_further(&self, step: u64) -> u64 {
        let longest = self.sealed.edges.iter().map(|edge| edge.minimum).max();
        step.min(longest.map_or(u64::MAX, |longest| longest.saturating_mul(64)))
    }

    /// the nodes that `node` leads to and that a pass has to visit after it
    fn before(&self, node: u32, late: &[bool], mut visit: impl FnMut(usize)) {
        let late_here = late[node as usize];
        for to in self.sealed.from(node).iter().flat_map(to) {
            if late_here == (late[to] || self.begins[to]) {
                visit(to);
            }
        }
    }

    /// an order for a pass: cluster by cluster as far as `before` allows
    fn turns(&self, late: &[bool], cluster: &[u32]) -> Vec<u32> {
        let nodes = self.order.len();
        let mut left = vec![0u32; nodes];
        for node in &self.order {
            self.before(*node, late, |to| left[to] += 1);
        }
        let key = |node: usize| Reverse((cluster[node], !late[node], node as u32));
        let mut ready: BinaryHeap<_> = (0..nodes)
            .filter(|node| left[*node] == 0)
            .map(key)
            .collect();
        let mut turns = Vec::with_capacity(nodes);
        while let Some(Reverse((.., node))) = ready.pop() {
            turns.push(node);
            self.before(node, late, |to| {
                left[to] -= 1;
                if left[to] == 0 {
                    ready.push(key(to));
                }
            });
        }
        turns
    }

    /// a thread for each node: one for all of a cluster. where that would leave one thread
    /// with much more than its share, each has a part of every cluster
    fn threads(&self, turns: &[u32], cluster: &[u32], threads: usize) -> Vec<u32> {
        let weight = |node: usize| {
            let first = &self.sealed.first;
            1 + u64::from(first[node + 1] - first[node])
        };
        let clusters = cluster.iter().max().map_or(0, |last| *last as usize + 1);
        let mut weights = vec![0u64; clusters];
        for (node, cluster) in cluster.iter().enumerate() {
            weights[*cluster as usize] += weight(node);
        }
        let share = |before: u64, weight: u64, total: u64| {
            let middle = u128::from(before) + u128::from(weight / 2);
            (middle * threads as u128 / u128::from(total)) as u32
        };
        let total: u64 = weights.iter().sum();
        let most = weights.iter().max().copied().unwrap_or(0);
        if 2 * most * threads as u64 <= 3 * total {
            let mut before = 0;
            for weight in &mut weights {
                let thread = share(before, *weight, total);
                before += *weight;
                *weight = u64::from(thread);
            }
            return cluster
                .iter()
                .map(|cluster| weights[*cluster as usize] as u32)
                .collect();
        }
        // nodes of a cluster that begin, and those as many hops behind them
        let mut depth = vec![0u32; cluster.len()];
        for node in &self.order {
            let next = depth[*node as usize] + 1;
            for to in self.sealed.from(*node).iter().flat_map(to) {
                if !self.begins[to] {
                    depth[to] = depth[to].max(next);
                }
            }
        }
        let mut totals = BTreeMap::new();
        for (node, depth) in depth.iter().enumerate() {
            *totals.entry((cluster[node], *depth)).or_insert(0) += weight(node);
        }
        let mut before = BTreeMap::new();
        let mut thread = vec![0; cluster.len()];
        for node in turns {
            let node = *node as usize;
            let group = (cluster[node], depth[node]);
            let before = before.entry(group).or_insert(0);
            thread[node] = share(*before, weight(node), totals[&group]);
            *before += weight(node);
        }
        thread
    }
}
