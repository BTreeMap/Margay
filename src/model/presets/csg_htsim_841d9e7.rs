#![doc = include_str!("csg-htsim-841d9e7.md")]

use super::Source;
use crate::kernel::Duration;
use crate::model::ndp::Config;

/// the simulator
pub const SOURCE: Source = Source {
    name: "csg-htsim-841d9e7",
    title: "csg-htsim at commit 841d9e7, sim/datacenter/main_ndp.cpp",
    link: "https://github.com/Broadcom/csg-htsim/tree/841d9e7",
    notes: include_str!("csg-htsim-841d9e7.md"),
};

/// packets a queue of a switch holds
pub const QUEUE: u64 = 15;

/// NDP on lines where a byte takes `byte`: packets of 9,000 bytes, headers of 64, a first
/// window of 15 packets, and pulls at 99% of the line
pub const fn ndp(byte: Duration) -> Config {
    let pull_gap = Duration::from_ps(byte.as_ps() * (9_000 + 64) * 100 / 99);
    Config {
        packet: 9_000,
        header: 64,
        window: 15,
        pull_gap,
        class: 1,
    }
}
