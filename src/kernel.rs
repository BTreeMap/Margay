//! orders and delivers events. knows no protocol: see docs/design.md

mod node;
mod time;

pub use node::{Incoming, Node, NodeId, Outbox, Outgoing, Source};
pub use time::{Duration, Time};
