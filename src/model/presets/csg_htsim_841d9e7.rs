#![doc = include_str!("csg-htsim-841d9e7.md")]

use super::Source;
use crate::kernel::Duration;
use crate::model::ndp::Config;
use crate::model::port::Speed;

/// the simulator
pub const SOURCE: Source = Source {
    name: "csg-htsim-841d9e7",
    title: "csg-htsim at commit 841d9e7, sim/datacenter/main_ndp.cpp",
    link: "https://github.com/Broadcom/csg-htsim/tree/841d9e7",
    notes: include_str!("csg-htsim-841d9e7.md"),
};

/// packets a queue of a switch holds
pub const QUEUE: u64 = 15;

/// NDP on links of `speed`: packets of 9,000 bytes, headers of 64, a first
/// window of 15 packets, and pulls at 99% of the link
pub const fn ndp(speed: Speed) -> Config {
    let pull_interval = Duration::from_ps(speed.time(9_000 + 64).as_ps() * 100 / 99);
    Config {
        mss: 9_000,
        header: 64,
        initial_window: 15,
        pull_interval,
        class: 1,
    }
}
