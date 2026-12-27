//! all a run starts from: nodes, edges, input events. checked as given

use super::error::InputError;
use super::node::{InEdge, Node, NodeId, OutEdge, rank};
use super::time::{Duration, Time};

/// a copy runs the same
pub struct Inputs<N: Node> {
    nodes: Vec<N>,
    edges: Vec<(u32, Edge)>,
    fan_out: Vec<u32>,
    fan_in: Vec<u32>,
    events: Vec<(u64, u32, N::Input)>,
}

/// where an edge leads: a node, or this many of consecutive ids, of which each message
/// goes to one
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Nodes(pub NodeId, pub u32);

impl From<NodeId> for Nodes {
    fn from(node: NodeId) -> Nodes {
        Nodes(node, 1)
    }
}

#[derive(Clone, Copy)]
pub(super) struct Edge {
    pub(super) to: u32,
    pub(super) count: u32,
    /// place of the edge among the sources of the nodes it leads to
    pub(super) rank: u32,
    pub(super) minimum: u64,
}

/// picoseconds of a time that an event can be at
pub(super) fn instant(time: Time) -> Result<u64, InputError> {
    let time = (time < Time::MAX).then_some(time.as_ps());
    time.ok_or(InputError::TimeOverflow)
}

/// edges grouped by sender: those of node `n` are `edges[first[n]..first[n + 1]]`
pub(super) struct Sealed<N: Node> {
    pub(super) nodes: Vec<N>,
    pub(super) first: Vec<u32>,
    pub(super) edges: Vec<Edge>,
    /// in order of time and node, and as given
    pub(super) events: Vec<(u64, u32, N::Input)>,
}

impl<N: Node> Sealed<N> {
    /// the edges from `node`
    pub(super) fn from(&self, node: u32) -> &[Edge] {
        &self.edges[self.first[node as usize] as usize..self.first[node as usize + 1] as usize]
    }
}

impl<N: Node + Clone> Clone for Inputs<N>
where
    N::Input: Clone,
{
    fn clone(&self) -> Inputs<N> {
        Inputs {
            nodes: self.nodes.clone(),
            edges: self.edges.clone(),
            fan_out: self.fan_out.clone(),
            fan_in: self.fan_in.clone(),
            events: self.events.clone(),
        }
    }
}

impl<N: Node> Default for Inputs<N> {
    fn default() -> Inputs<N> {
        Inputs {
            nodes: Vec::new(),
            edges: Vec::new(),
            fan_out: Vec::new(),
            fan_in: Vec::new(),
            events: Vec::new(),
        }
    }
}

impl<N: Node> Inputs<N> {
    pub fn new() -> Inputs<N> {
        Inputs::default()
    }

    pub fn node(&mut self, node: N) -> Result<NodeId, InputError> {
        let id = u32::try_from(self.nodes.len()).map_err(|_| InputError::TooLarge)?;
        self.nodes.push(node);
        self.fan_out.push(0);
        self.fan_in.push(0);
        Ok(NodeId(id))
    }

    /// returns the edge's number at each end: at every node it leads to, one more than any
    /// of them had. nodes it leads to run on one thread
    pub fn edge(
        &mut self,
        from: NodeId,
        to: impl Into<Nodes>,
        minimum: Duration,
    ) -> Result<(OutEdge, InEdge), InputError> {
        let Nodes(to, count) = to.into();
        self.known(from)?;
        self.known(to)?;
        let last = count.checked_sub(1).and_then(|more| to.0.checked_add(more));
        self.known(NodeId(last.ok_or(InputError::NoSuchNode(to))?))?;
        if minimum == Duration::ZERO {
            return Err(InputError::ZeroDelay { from, to });
        }
        let out = self.fan_out[from.0 as usize];
        let into = &mut self.fan_in[to.0 as usize..][..count as usize];
        let number = into.iter().copied().max().unwrap_or(0);
        let rank = number
            .checked_add(rank::EDGES)
            .ok_or(InputError::TooLarge)?;
        if self.edges.len() >= u32::MAX as usize {
            return Err(InputError::TooLarge);
        }
        into.fill(number + 1);
        self.fan_out[from.0 as usize] = out + 1;
        let edge = Edge {
            to: to.0,
            count,
            rank,
            minimum: minimum.as_ps(),
        };
        self.edges.push((from.0, edge));
        Ok((OutEdge(out), InEdge(number)))
    }

    /// simultaneous input events of a node keep the order given
    pub fn event(&mut self, time: Time, node: NodeId, input: N::Input) -> Result<(), InputError> {
        self.known(node)?;
        self.events.push((instant(time)?, node.0, input));
        Ok(())
    }

    fn known(&self, node: NodeId) -> Result<(), InputError> {
        match (node.0 as usize) < self.nodes.len() {
            true => Ok(()),
            false => Err(InputError::NoSuchNode(node)),
        }
    }

    pub(super) fn seal(self) -> Sealed<N> {
        let mut first = Vec::with_capacity(self.nodes.len() + 1);
        let mut total = 0;
        for count in &self.fan_out {
            first.push(total);
            total += count;
        }
        first.push(total);
        // both stable: an edge's number at its sender is its place in the group
        let (mut edges, mut events) = (self.edges, self.events);
        edges.sort_by_key(|(from, _)| *from);
        events.sort_by_key(|(time, node, _)| (*time, *node));
        Sealed {
            nodes: self.nodes,
            first,
            edges: edges.into_iter().map(|(_, edge)| edge).collect(),
            events,
        }
    }
}
