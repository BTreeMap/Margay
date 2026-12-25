//! all a run starts from: nodes, edges, input events. checked as given

use super::error::InputError;
use super::node::{Incoming, Node, NodeId, Outgoing, Source};
use super::time::{Duration, Time};

/// nodes, edges and input events of one run. a copy runs the same
pub struct Inputs<N: Node> {
    nodes: Vec<N>,
    edges: Vec<(u32, Edge)>,
    fan_out: Vec<u32>,
    fan_in: Vec<u32>,
    events: Vec<(u64, u32, N::Message)>,
}

#[derive(Clone, Copy)]
pub(super) struct Edge {
    pub(super) to: u32,
    /// place of the edge among the sources of `to`
    pub(super) rank: u32,
    pub(super) minimum: u64,
}

/// edges grouped by sender: those of node `n` are `edges[first[n]..first[n + 1]]`
pub(super) struct Sealed<N: Node> {
    pub(super) nodes: Vec<N>,
    pub(super) first: Vec<u32>,
    pub(super) edges: Vec<Edge>,
    pub(super) events: Vec<(u64, u32, N::Message)>,
}

impl<N: Node + Clone> Clone for Inputs<N>
where
    N::Message: Clone,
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
    /// no nodes yet
    pub fn new() -> Inputs<N> {
        Inputs::default()
    }

    /// adds a node
    pub fn node(&mut self, node: N) -> Result<NodeId, InputError> {
        let id = u32::try_from(self.nodes.len()).map_err(|_| InputError::TooLarge)?;
        self.nodes.push(node);
        self.fan_out.push(0);
        self.fan_in.push(0);
        Ok(NodeId(id))
    }

    /// adds an edge. returns its number at each end
    pub fn edge(
        &mut self,
        from: NodeId,
        to: NodeId,
        minimum: Duration,
    ) -> Result<(Outgoing, Incoming), InputError> {
        self.known(from)?;
        self.known(to)?;
        if minimum == Duration::ZERO {
            return Err(InputError::ZeroDelay { from, to });
        }
        let (out, into) = (self.fan_out[from.0 as usize], self.fan_in[to.0 as usize]);
        let rank = into
            .checked_add(Source::EDGES)
            .ok_or(InputError::TooLarge)?;
        if self.edges.len() >= u32::MAX as usize || out == u32::MAX {
            return Err(InputError::TooLarge);
        }
        self.fan_out[from.0 as usize] = out + 1;
        self.fan_in[to.0 as usize] = into + 1;
        let edge = Edge {
            to: to.0,
            rank,
            minimum: minimum.as_ps(),
        };
        self.edges.push((from.0, edge));
        Ok((Outgoing(out), Incoming(into)))
    }

    /// adds an input event. same-time events of a node keep the order given
    pub fn event(
        &mut self,
        time: Time,
        node: NodeId,
        message: N::Message,
    ) -> Result<(), InputError> {
        self.known(node)?;
        self.events.push((time.as_ps(), node.0, message));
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
        // stable: an edge's number at its sender is its place in the group
        let mut edges = self.edges;
        edges.sort_by_key(|(from, _)| *from);
        Sealed {
            nodes: self.nodes,
            first,
            edges: edges.into_iter().map(|(_, edge)| edge).collect(),
            events: self.events,
        }
    }
}
