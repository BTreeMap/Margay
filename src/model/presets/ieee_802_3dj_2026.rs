#![doc = include_str!("ieee-802.3dj-2026.md")]

use super::Source;
use crate::kernel::Duration;
use crate::model::port::{Line, Loss};

/// the standard, as reported
pub const SOURCE: Source = Source {
    name: "ieee-802.3dj-2026",
    title: "IEEE Std 802.3 with its amendment 802.3dj-2026, as reported by the IEEE ComSoc technology blog",
    link: "https://techblog.comsoc.org/2026/12/12/what-the-ieee-802-3dj-standard-and-1-6tbe-mean-for-high-speed-lans-and-infiniband/",
    notes: include_str!("ieee-802.3dj-2026.md"),
};

/// speeds of Ethernet with a standard, in Gb/s
pub const SPEEDS: [u64; 10] = [1, 10, 25, 40, 50, 100, 200, 400, 800, 1_600];

/// Ethernet at `gbps` over `reach`: 8 bytes before each packet and 12 idle after.
/// a byte takes a whole number of picoseconds at every speed in `SPEEDS`
pub const fn ethernet(gbps: u64, reach: Duration) -> Line {
    Line {
        byte: Duration::from_ps(8_000 / gbps),
        preamble: 8,
        gap: 12,
        reach,
        loss: Loss::None,
    }
}
