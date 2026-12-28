//! the edges of the nodes of one thread, and what they allow

use super::bounds::END;
use super::error::Rule;
use super::inputs::Edge;
use super::node::OutEdge;
use super::time::{Duration, Time};

#[derive(Clone, Default)]
pub(super) struct Edges {
    /// edges of the node at place `p`: `edges[first[p]..first[p + 1]]`
    first: Vec<u32>,
    edges: Vec<EdgeState>,
    /// of the node being visited: the first, and how many
    from: u32,
    count: u32,
}

#[derive(Clone, Copy)]
struct EdgeState {
    minimum: u64,
    /// arrival of the last message
    last: u64,
    to: To,
}

/// the node at the far end: its thread, its place there, and the edge's number among those
/// that lead to it
#[derive(Clone, Copy)]
pub(super) struct To {
    pub(super) thread: u32,
    pub(super) place: u32,
    pub(super) rank: u32,
}

impl Edges {
    pub(super) fn new() -> Edges {
        Edges {
            first: vec![0],
            ..Edges::default()
        }
    }

    /// the node of the next place, with its edges. `home`: thread and place of every node
    pub(super) fn node(&mut self, edges: &[Edge], home: &[(u32, u32)]) {
        self.edges.extend(edges.iter().map(|edge| {
            let (thread, place) = home[edge.to as usize];
            let rank = edge.rank;
            EdgeState {
                minimum: edge.minimum,
                last: 0,
                to: To {
                    thread,
                    place,
                    rank,
                },
            }
        }));
        self.first.push(self.edges.len() as u32);
    }

    /// the node at `place` is visited
    #[inline(always)]
    pub(super) fn begin(&mut self, place: u32) {
        let [from, end] = [place, place + 1].map(|place| self.first[place as usize]);
        (self.from, self.count) = (from, end - from);
    }

    /// checks a message of that node that leaves and arrives at these times
    #[inline(always)]
    pub(super) fn send(&mut self, number: OutEdge, (now, time): (u64, u64)) -> Result<To, Rule> {
        if number.0 >= self.count {
            return Err(Rule::NoSuchEdge(number));
        }
        let edge = &mut self.edges[(self.from + number.0) as usize];
        if time < now.saturating_add(edge.minimum) || time < edge.last || time >= END {
            return Err(edge.why(number, (now, time)));
        }
        edge.last = time;
        Ok(edge.to)
    }
}

impl EdgeState {
    #[cold]
    fn why(&self, edge: OutEdge, (now, time): (u64, u64)) -> Rule {
        if time >= END {
            Rule::TimeOverflow
        } else if time < now.saturating_add(self.minimum) {
            Rule::ShortDelay {
                edge,
                delay: Duration::from_ps(time.saturating_sub(now)),
                minimum: Duration::from_ps(self.minimum),
            }
        } else {
            Rule::OutOfOrder {
                edge,
                arrival: Time::from_ps(time),
                last: Time::from_ps(self.last),
            }
        }
    }
}
