//! all a run starts from: nodes, edges, input events. checked as given

use super::error::InputError;
use super::node::{InEdge, Node, NodeId, OutEdge};
use super::time::{Duration, Time};

/// a copy runs the same
pub struct Inputs<N: Node> {
    nodes: Vec<N>,
    edges: Vec<(u32, Edge)>,
    fan_out: Vec<u32>,
    fan_in: Vec<u32>,
    events: Vec<(u64, u32, N::Input)>,
}

#[derive(Clone, Copy)]
pub(super) struct Edge {
    pub(super) to: u32,
    /// place of the edge among those that lead to its node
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
    /// by node: how many edges lead to it
    pub(super) fan_in: Vec<u32>,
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

    /// returns the edge's number at each end
    pub fn edge(
        &mut self,
        from: NodeId,
        to: NodeId,
        minimum: Duration,
    ) -> Result<(OutEdge, InEdge), InputError> {
        self.known(from)?;
        self.known(to)?;
        if minimum == Duration::ZERO {
            return Err(InputError::ZeroDelay { from, to });
        }
        if self.edges.len() >= u32::MAX as usize {
            return Err(InputError::TooLarge);
        }
        let out = &mut self.fan_out[from.0 as usize];
        let into = &mut self.fan_in[to.0 as usize];
        let ends = (OutEdge(*out), InEdge(*into));
        (*out, *into) = (*out + 1, *into + 1);
        let edge = Edge {
            to: to.0,
            rank: ends.1.0,
            minimum: minimum.as_ps(),
        };
        self.edges.push((from.0, edge));
        Ok(ends)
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
            fan_in: self.fan_in,
            events,
        }
    }
}
