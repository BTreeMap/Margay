//! what the kernel refuses: bad input before a run, a broken rule during one

use super::node::{NodeId, Outgoing};
use super::time::{Duration, Time};
use std::error::Error;
use std::fmt;

/// input refused before the first event
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum InputError {
    /// no node has this id
    NoSuchNode(NodeId),
    /// edge with a minimum delay of zero
    ZeroDelay {
        /// sending end
        from: NodeId,
        /// receiving end
        to: NodeId,
    },
    /// more nodes or edges than 32 bits count
    TooLarge,
}

/// a handler broke a rule of the kernel. the run is over
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Violation {
    /// time of the event being handled
    pub time: Time,
    /// node whose handler it was
    pub node: NodeId,
    /// what it did
    pub rule: Rule,
}

/// rule a handler can break
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Rule {
    /// send on an edge the node does not have
    NoSuchEdge(Outgoing),
    /// send with less than the edge's minimum delay
    ShortDelay {
        /// edge sent on
        edge: Outgoing,
        /// delay asked for
        delay: Duration,
        /// least the edge allows
        minimum: Duration,
    },
    /// send that would arrive before an earlier one on the same edge
    OutOfOrder {
        /// edge sent on
        edge: Outgoing,
        /// arrival asked for
        arrival: Time,
        /// arrival of the send before
        last: Time,
    },
    /// timer with no delay
    ZeroTimer,
    /// arrival past the last instant
    TimeOverflow,
}

impl fmt::Display for InputError {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        match self {
            InputError::NoSuchNode(node) => write!(f, "no node {}", node.0),
            InputError::ZeroDelay { from, to } => {
                write!(f, "edge from node {} to node {} has no delay", from.0, to.0)
            }
            InputError::TooLarge => write!(f, "more than 2^32 nodes or edges"),
        }
    }
}

impl fmt::Display for Violation {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        write!(f, "node {} at {}: {}", self.node.0, self.time, self.rule)
    }
}

impl fmt::Display for Rule {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        match self {
            Rule::NoSuchEdge(edge) => write!(f, "no outgoing edge {}", edge.0),
            Rule::ShortDelay {
                edge,
                delay,
                minimum,
            } => write!(f, "delay {delay} on edge {}, minimum {minimum}", edge.0),
            Rule::OutOfOrder {
                edge,
                arrival,
                last,
            } => write!(
                f,
                "arrival {arrival} on edge {}, after one at {last}",
                edge.0
            ),
            Rule::ZeroTimer => write!(f, "timer with no delay"),
            Rule::TimeOverflow => write!(f, "arrival past 2^64 ps"),
        }
    }
}

impl Error for InputError {}
impl Error for Violation {}
