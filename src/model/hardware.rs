//! numbers of hardware in production at the end of 2026. docs/hardware.md says
//! where each was read. every one is a default that a description can replace

use super::port::Line;
use crate::kernel::Duration;

/// speeds of Ethernet with a standard, in Gb/s. the last since IEEE Std 802.3dj-2026
pub const SPEEDS: [u64; 10] = [1, 10, 25, 40, 50, 100, 200, 400, 800, 1_600];

/// first bit in to first bit out of Broadcom's Tomahawk Ultra, as Broadcom gives it.
/// for a switch that takes this, see `Network::cut_through`
pub const TOMAHAWK_ULTRA: Duration = Duration::from_ns(250);

/// time a signal takes through `metres` of glass or copper: about 5 ns a metre
pub const fn cable(metres: u64) -> Duration {
    Duration::from_ps(5_000 * metres)
}

/// Ethernet at `gbps` over `reach`: 8 bytes before each frame and 12 idle after.
/// a byte takes a whole number of picoseconds at every speed in `SPEEDS`
pub const fn ethernet(gbps: u64, reach: Duration) -> Line {
    Line {
        byte: Duration::from_ps(8_000 / gbps),
        preamble: 8,
        gap: 12,
        reach,
    }
}
