//! how `Parallel` goes through the parts of the nodes. a pass takes every part one step
//! further in time, and some run ahead of others: each by its reach, the minimum delay on a
//! path to it from the first nodes, which in a network are best the hosts. so none is ahead
//! of another by more than a message between them takes. a pass visits a part
//! after those it hears from, and a message can be for the same pass, but in a loop some edge
//! leads back, and is for a later one. the least that any of those has to spare is the step:
//! in a network the way from a host to its switch and back. (Lubachevsky's bounded lag, 1989,
//! and Ayani's distance between objects, 1989, bound a node by such distances too.)
//! the order of a pass keeps a part close to what it hears from: a switch follows its hosts

use super::bounds::{self, Visit};
use super::inputs::Sealed;
use super::node::Node;
use std::cmp::Reverse;
use std::collections::{BTreeMap, BinaryHeap};

/// all by the places of the parts in `Sealed::parts`
pub(super) struct Plan {
    pub(super) visits: Vec<Visit>,
    /// parts of a pass between which threads exchange messages
    pub(super) phases: usize,
    pub(super) step: u64,
    /// how many passes after the one that sends it a message is for, at most, if it takes no
    /// longer than its edge says
    pub(super) ahead: Vec<u64>,
    /// the thread, which is one for all of a node, and the place among the parts there. a
    /// thread visits those of a phase in the order of their places
    pub(super) home: Vec<(u32, u32)>,
}

impl Plan {
    /// whether no message can come late, over any edge or from part to part
    pub(super) fn is_safe<N: Node>(&self, sealed: &Sealed<N>) -> bool {
        let is_safe = |from: usize, to: usize, delay| {
            let (visit, next) = (self.visits[from], self.visits[to]);
            let ((thread, place), (other, later)) = (self.home[from], self.home[to]);
            // threads hand over what they send at the end of a phase
            let after = visit.phase < next.phase
                || visit.phase == next.phase && thread == other && place < later;
            bounds::is_safe(self.step, visit, next, delay, after)
        };
        (0..sealed.parts.len()).all(|from| {
            let mut edges = sealed.from(from as u32);
            edges.all(|edge| is_safe(from, edge.to as usize, edge.minimum))
        })
    }
}

pub(super) fn plan<N: Node>(sealed: &Sealed<N>, threads: usize) -> Plan {
    let parts = sealed.parts.len();
    // the hosts are nodes that few others send to: we try some that are alike in that
    let mut few = sealed.fan_in.clone();
    few.sort_unstable();
    few.dedup();
    let graphs = (few.into_iter().take(3)).map(|fan_in| Graph::new(sealed, fan_in));
    let longest = graphs.reduce(|best, next| {
        if next.step() > best.step() {
            next
        } else {
            best
        }
    });
    let graph = longest.unwrap_or_else(|| Graph::new(sealed, 0));
    let cluster = graph.clusters();
    let turns = graph.turns(&cluster);
    let thread = graph.threads(&cluster, threads);
    let (mut phase, mut home, mut places) =
        (vec![0u32; parts], vec![(0, 0); parts], vec![0; threads]);
    for part in &turns {
        let at = *part as usize;
        for to in graph.ahead(*part) {
            let later = phase[at] + u32::from(thread[at] != thread[to]);
            phase[to] = phase[to].max(later);
        }
        let place = &mut places[thread[at] as usize];
        home[at] = (thread[at], *place);
        *place += 1;
    }
    let step = graph.step();
    let mut ahead = vec![0; parts];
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
    /// by part
    reach: Vec<u64>,
    /// the parts, each before those it leads to, but where an edge closes a loop
    order: Vec<u32>,
    /// by part, its place there
    rank: Vec<u32>,
}

/// a part that hears from several clusters alike
const SHARED: u32 = u32::MAX;

impl<N: Node> Graph<'_, N> {
    /// paths begin at the nodes that `first` edges lead to
    fn new(sealed: &Sealed<N>, first: u32) -> Graph<'_, N> {
        let mut graph = Graph {
            sealed,
            reach: Vec::new(),
            order: (0..sealed.parts.len() as u32).collect(),
            rank: vec![0; sealed.parts.len()],
        };
        let is_first = graph.measure(first);
        let (level, reach) = (graph.levels(&is_first), &graph.reach);
        (graph.order).sort_by_key(|part| (level[*part as usize], reach[*part as usize], *part));
        for (rank, part) in (0..).zip(&graph.order) {
            graph.rank[*part as usize] = rank;
        }
        graph
    }

    /// the shortest paths from the nodes with `first` incoming edges, or from one of them if
    /// some are next to each other. and from one more of those that are left as long as some are
    /// not on any. returns, by part, whether paths begin there
    fn measure(&mut self, first: u32) -> Vec<bool> {
        let sealed = self.sealed;
        let fan_in = |part: u32| sealed.fan_in[sealed.parts[part as usize].node.0 as usize];
        let is_first = |part: u32| fan_in(part) == first;
        let mut order = self.order.clone();
        order.sort_by_key(|part| (!is_first(*part), fan_in(*part)));
        let mut edges =
            (order.iter().take_while(|part| is_first(**part))).flat_map(|part| sealed.from(*part));
        let apart = !edges.any(|edge| is_first(edge.to));
        self.reach = vec![u64::MAX; order.len()];
        let (mut from, mut begins) = (BinaryHeap::new(), vec![false; order.len()]);
        for part in order {
            if !apart || !is_first(part) {
                self.spread(&mut from);
            }
            if self.reach[part as usize] == u64::MAX {
                self.reach[part as usize] = 0;
                begins[part as usize] = true;
                from.push(Reverse((0, part)));
            }
        }
        self.spread(&mut from);
        begins
    }

    fn spread(&mut self, from: &mut BinaryHeap<Reverse<(u64, u32)>>) {
        while let Some(Reverse((so_far, part))) = from.pop() {
            if so_far > self.reach[part as usize] {
                continue;
            }
            for edge in self.sealed.from(part) {
                let further = so_far.saturating_add(edge.minimum);
                let reach = &mut self.reach[edge.to as usize];
                if further < *reach {
                    *reach = further;
                    from.push(Reverse((further, edge.to)));
                }
            }
        }
    }

    /// by part: an edge leads from a lower level to a higher one, unless it is in a loop, whose
    /// parts are all of one level. edges to where paths begin do not count
    fn levels(&self, is_first: &[bool]) -> Vec<u32> {
        let ring = self.loops(is_first);
        let mut order = self.order.clone();
        order.sort_by_key(|part| Reverse(ring[*part as usize]));
        let mut level = vec![0; order.len()];
        for part in order {
            let own = ring[part as usize];
            for edge in self.sealed.from(part) {
                let to = ring[edge.to as usize];
                if to != own && !is_first[edge.to as usize] {
                    level[to as usize] = level[to as usize].max(level[own as usize] + 1);
                }
            }
        }
        ring.iter().map(|ring| level[*ring as usize]).collect()
    }

    /// by part: one number for all that lead to each other, and a lower one for what they lead
    /// to beside (Tarjan's strongly connected components, 1972)
    fn loops(&self, is_first: &[bool]) -> Vec<u32> {
        const NONE: u32 = u32::MAX;
        let count = self.order.len();
        let (mut found, mut least, mut ring) =
            (vec![NONE; count], vec![NONE; count], vec![NONE; count]);
        let (mut open, mut finds, mut rings) = (Vec::new(), 0, 0);
        for start in 0..count as u32 {
            let mut path = Vec::new();
            let mut next = (found[start as usize] == NONE).then_some(start);
            loop {
                if let Some(part) = next.take() {
                    (found[part as usize], least[part as usize]) = (finds, finds);
                    finds += 1;
                    open.push(part);
                    path.push((part, self.sealed.from(part)));
                }
                let Some((part, edges)) = path.last_mut() else {
                    break;
                };
                let at = *part as usize;
                if let Some(edge) = edges.find(|edge| !is_first[edge.to as usize]) {
                    let to = edge.to as usize;
                    if found[to] == NONE {
                        next = Some(edge.to);
                    } else if ring[to] == NONE {
                        least[at] = least[at].min(found[to]);
                    }
                    continue;
                }
                path.pop();
                if let Some((before, _)) = path.last() {
                    least[*before as usize] = least[*before as usize].min(least[at]);
                }
                if least[at] == found[at] {
                    let own = open.iter().rposition(|part| *part as usize == at);
                    for part in open.drain(own.unwrap_or(0)..) {
                        ring[part as usize] = rings;
                    }
                    rings += 1;
                }
            }
        }
        ring
    }

    /// whether a pass visits `to` after `from`
    fn is_ahead(&self, from: u32, to: u32) -> bool {
        self.rank[from as usize] < self.rank[to as usize]
    }

    /// the parts that `part` leads to and that a pass visits after it
    fn ahead(&self, part: u32) -> impl Iterator<Item = usize> {
        let edges = self.sealed.from(part).map(|edge| edge.to);
        (edges.filter(move |to| self.is_ahead(part, *to))).map(|to| to as usize)
    }

    /// where no edge leads back a pass could run to the end, and would hold all that is sent
    /// until then: it goes 64 of the longest edges far
    fn step(&self) -> u64 {
        let (mut step, mut longest) = (u64::MAX, 0);
        for part in &self.order {
            for edge in self.sealed.from(*part) {
                longest = edge.minimum.max(longest);
                if !self.is_ahead(*part, edge.to) {
                    let lead = self.reach[*part as usize] - self.reach[edge.to as usize];
                    step = step.min(edge.minimum.saturating_add(lead));
                }
            }
        }
        match longest {
            0 => step,
            _ => step.min(longest.saturating_mul(64)),
        }
    }

    /// parts to visit together: those that hear from none before them and send to the same
    /// first part, and what hears from one cluster alone
    fn clusters(&self) -> Vec<u32> {
        const NONE: u32 = u32::MAX - 1;
        let mut cluster = vec![NONE; self.order.len()];
        let mut first = BTreeMap::new();
        for part in &self.order {
            let at = *part as usize;
            if cluster[at] == NONE {
                let to = self.sealed.from(*part).next().map(|edge| edge.to);
                let next = first.len() as u32;
                cluster[at] = *first.entry(to).or_insert(next);
            }
            for to in self.ahead(*part) {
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
        for part in &self.order {
            self.ahead(*part).for_each(|to| left[to] += 1);
        }
        let key = |part: usize| Reverse((cluster[part], self.reach[part], part as u32));
        let mut ready: BinaryHeap<_> = (0..left.len())
            .filter(|part| left[*part] == 0)
            .map(key)
            .collect();
        let mut turns = Vec::with_capacity(left.len());
        while let Some(Reverse((.., part))) = ready.pop() {
            turns.push(part);
            for to in self.ahead(part) {
                left[to] -= 1;
                if left[to] == 0 {
                    ready.push(key(to));
                }
            }
        }
        turns
    }

    /// a thread for each part: one for all of a cluster, if no cluster has much more than the
    /// share of a thread. the parts of no cluster, and otherwise all, go to the threads by
    /// their distance from the first ones, so that every phase has work for each. what is not
    /// the first part of a node goes with it
    fn threads(&self, cluster: &[u32], threads: usize) -> Vec<u32> {
        let parts = &self.sealed.parts;
        let weight = |part: usize| 1 + self.sealed.from(part as u32).count() as u64;
        let share = |before: u64, weight: u64, total: u64| {
            let middle = u128::from(before) + u128::from(weight / 2);
            (middle * threads as u128 / u128::from(total)) as u32
        };
        let mut weights = BTreeMap::new();
        for (part, cluster) in (cluster.iter().enumerate()).filter(|(_, at)| **at != SHARED) {
            *weights.entry(*cluster).or_insert(0) += weight(part);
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
        // hops from the first parts, the most there are
        let mut depth = vec![0u32; cluster.len()];
        for part in &self.order {
            let next = depth[*part as usize] + 1;
            self.ahead(*part)
                .for_each(|to| depth[to] = depth[to].max(next));
        }
        let alone = |part: usize| parts[part].number == 0 && (!whole || cluster[part] == SHARED);
        let mut totals = BTreeMap::new();
        for part in (0..cluster.len()).filter(|part| alone(*part)) {
            *totals.entry(depth[part]).or_insert(0) += weight(part);
        }
        let mut before = BTreeMap::new();
        let mut thread: Vec<u32> = Vec::with_capacity(cluster.len());
        for part in 0..cluster.len() {
            thread.push(if parts[part].number > 0 {
                thread[part - 1]
            } else if alone(part) {
                let before = before.entry(depth[part]).or_insert(0);
                let thread = share(*before, weight(part), totals[&depth[part]]);
                *before += weight(part);
                thread
            } else {
                weights[&cluster[part]] as u32
            });
        }
        thread
    }
}
