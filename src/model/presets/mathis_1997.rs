#![doc = include_str!("mathis-1997.md")]

use super::Source;
use crate::kernel::Duration;

/// the paper
pub const SOURCE: Source = Source {
    name: "mathis-1997",
    title: "Mathis et al., The Macroscopic Behavior of the TCP Congestion Avoidance Algorithm, CCR 1997",
    link: "https://doi.org/10.1145/263932.264023",
    notes: include_str!("mathis-1997.md"),
};

/// payloads of a segment in the paper's simulations
pub const SEGMENTS: [u32; 3] = [536, 1_460, 4_312];

/// from sender to receiver: the least and the most in the paper's simulations
pub const ONE_WAY: (Duration, Duration) = (Duration::from_ms(3), Duration::from_ms(300));

/// the paper's C for a loss every so many packets: every packet acknowledged, every second
pub const PERIODIC: (f64, f64) = (1.22, 0.87);

/// the paper's C for losses by chance: every packet acknowledged, every second
pub const RANDOM: (f64, f64) = (1.31, 0.93);
