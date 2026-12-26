//! orders and delivers events. knows no protocol: see docs/design.md

mod calendar;
mod checksum;
mod error;
mod events;
mod inputs;
mod node;
mod parallel;
mod plan;
mod sequential;
mod time;
mod trace;

pub use checksum::Checksum;
pub use error::{InputError, Rule, Violation};
pub use inputs::{Inputs, Nodes};
pub use node::{Incoming, Node, NodeId, Outbox, OutboxOf, Outgoing};
pub use parallel::Parallel;
pub use sequential::Sequential;
pub use time::{Duration, Time};
pub use trace::Sink;
