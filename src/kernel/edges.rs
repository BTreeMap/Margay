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
    pub(super) minimum: u64,
    /// arrival of the last message
    pub(super) last: u64,
    /// where the next message goes if it arrives before `until`: to where the last one went, with
    /// the same base
    pub(super) until: u64,
    pub(super) base: u64,
    pub(super) slot: u32,
    pub(super) to: To,
    /// place of the part it is from
    from: u32,
}

/// the part at the far end: its place among those that this thread sends to, and the edge's
/// number among those that lead to its node
#[derive(Clone, Copy)]
pub(super) struct To {
    pub(super) place: u32,
    pub(super) rank: u32,
}

impl Edges {
    /// adds those of a node. `place`: that of a part. returns where they begin
    pub(super) fn node(&mut self, edges: &[Edge], mut place: impl FnMut(u32) -> u32) -> u32 {
        let first = self.edges.len() as u32;
        self.edges.extend(edges.iter().map(|edge| EdgeState {
            minimum: edge.minimum,
            last: 0,
            until: 0,
            base: 0,
            slot: 0,
            to: To {
                place: place(edge.to),
                rank: edge.rank,
            },
            from: place(edge.from),
        }));
        first
    }

    /// all messages of a run have been rearranged
    pub(super) fn forget(&mut self) {
        self.edges.iter_mut().for_each(|edge| edge.until = 0);
    }

    /// the edge, if a message from the part `at` that leaves and arrives at these times may take
    /// it, and goes where the last one went
    #[inline(always)]
    pub(super) fn again(
        &mut self,
        at: &At,
        number: OutEdge,
        (now, time): (u64, u64),
    ) -> Option<&mut EdgeState> {
        let edge = (self.edges).get_mut(at.edges as usize + number.0 as usize)?;
        let is_slow = time.checked_sub(now)? >= edge.minimum;
        if edge.from != at.place || !is_slow || time < edge.last || time >= edge.until {
            return None;
        }
        edge.last = time;
        Some(edge)
    }

    /// an edge of the part `at`, if the last message over it went where the next one may go
    #[inline(always)]
    pub(super) fn open(&mut self, at: &At, number: OutEdge) -> Option<&mut EdgeState> {
        let edge = (self.edges).get_mut(at.edges as usize + number.0 as usize)?;
        (edge.from == at.place && edge.last < edge.until).then_some(edge)
    }

    /// checks a message from the part `at` that leaves and arrives at these times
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
