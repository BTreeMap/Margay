#![doc = include_str!("ndp-2017.md")]

use super::{Source, csg_htsim_841d9e7};
use crate::kernel::Duration;
use crate::model::ndp::Config;

/// the paper
pub const SOURCE: Source = Source {
    name: "ndp-2017",
    title: "Handley et al., Re-architecting datacenter networks and stacks for low latency and high performance, SIGCOMM 2017",
    link: "https://doi.org/10.1145/3098822.3098825",
    notes: include_str!("ndp-2017.md"),
};

/// packets a queue of a switch holds
pub const QUEUE: u64 = 8;

/// NDP as the paper simulates it: a first window of 30 packets. the rest as htsim has it
pub const fn ndp(byte: Duration) -> Config {
    Config {
        window: 30,
        ..csg_htsim_841d9e7::ndp(byte)
    }
}
