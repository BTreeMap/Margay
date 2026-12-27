#![doc = include_str!("abm-2022.md")]

use super::Source;
use crate::kernel::Duration;
use crate::model::buffer::Alpha;
use crate::model::port::{Link, Speed};
use crate::model::program::abm::Config;
use crate::model::tcp::Segment;
use std::sync::Arc;

/// the paper
pub const SOURCE: Source = Source {
    name: "abm-2022",
    title: "Addanki et al., ABM: Active Buffer Management in Datacenters, SIGCOMM 2022",
    link: "https://doi.org/10.1145/3544216.3544252",
    notes: include_str!("abm-2022.md"),
};

/// leaves, spines, and hosts at a leaf: the shape `LeafSpine::new` takes
pub const SHAPE: (u32, u32, u32) = (8, 8, 32);
pub const LINK: Link = Link::new(Speed::gbps(10), Duration::from_us(10));
pub const RTT: Duration = Duration::from_us(80);
/// of a switch
pub const BUFFER: u64 = 3_932_160;

/// for TCP with ACKs in class 0 and data in class 1
pub fn abm() -> Config<Segment> {
    Config {
        alphas: Arc::new([Alpha(1, 2); 2]),
        unscheduled: |segment| match segment {
            Segment::Data { seq, .. } => *seq < 100_000,
            Segment::Ack { .. } => true,
        },
        unscheduled_alpha: Alpha(64, 1),
        interval: RTT,
        congested: |queued, threshold| 1_024 * u64::from(queued * 10 >= threshold * 9),
    }
}
