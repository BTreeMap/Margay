//! the edges from the nodes of one thread, and what they allow

use super::bounds::END;
use super::error::Rule;
use super::inputs::Edge;
use super::node::{At, OutEdge};
use super::time::{Duration, Time};

#[derive(Clone, Default)]
pub(super) struct Edges {
    /// those of a node next to each other
    edges: Vec<EdgeState>,
}

#[derive(Clone, Copy)]
pub(super) struct EdgeState {
    minimum: u64,
    /// arrival of the last message
    last: u64,
    /// where the next message goes if it arrives before `until`: to where the last one went
    pub(super) until: u64,
    pub(super) slot: u32,
    pub(super) to: To,
    /// place of the part it is from
    from: u32,
}

/// the part at the far end: its thread, its place there, and the edge's number among those
/// that lead to its node
#[derive(Clone, Copy)]
pub(super) struct To {
    pub(super) thread: u32,
    pub(super) place: u32,
    pub(super) rank: u32,
}

impl Edges {
    /// adds those of a node. `home`: thread and place of every part. returns where they begin
    pub(super) fn node(&mut self, edges: &[Edge], home: &[(u32, u32)]) -> u32 {
        let first = self.edges.len() as u32;
        self.edges.extend(edges.iter().map(|edge| {
            let (thread, place) = home[edge.to as usize];
            let rank = edge.rank;
            EdgeState {
                minimum: edge.minimum,
                last: 0,
                until: 0,
                slot: 0,
                to: To {
                    thread,
                    place,
                    rank,
                },
                from: home[edge.from as usize].1,
            }
        }));
        first
    }

    /// passes start anew
    pub(super) fn restart(&mut self) {
        self.edges.iter_mut().for_each(|edge| edge.until = 0);
    }

    /// checks a message from the part `at` that leaves and arrives at these times
    #[inline(always)]
    pub(super) fn send(
        &mut self,
        at: &At,
        number: OutEdge,
        (now, time): (u64, u64),
    ) -> Result<&mut EdgeState, Rule> {
        let edge = self.edges.get_mut(at.edges as usize + number.0 as usize);
        let Some(edge) = edge.filter(|edge| edge.from == at.place) else {
            return Err(Rule::NoSuchEdge(number));
        };
        if time < now.saturating_add(edge.minimum) || time < edge.last || time >= END {
            return Err(edge.why(number, (now, time)));
        }
        edge.last = time;
        Ok(edge)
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
