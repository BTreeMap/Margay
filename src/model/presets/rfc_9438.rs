#![doc = include_str!("rfc-9438.md")]

use super::Source;
use crate::model::tcp::{Algorithm, Cubic, cubic};

/// the RFC
pub const SOURCE: Source = Source {
    name: "rfc-9438",
    title: "Xu, Ha, Rhee, Goel and Eggert, CUBIC for Fast and Long-Distance Networks, RFC 9438, August 2023",
    link: "https://www.rfc-editor.org/rfc/rfc9438",
    notes: include_str!("rfc-9438.md"),
};

/// C of 0.4, beta_cubic of 0.7
pub const PARAMETERS: cubic::Config = cubic::Config {
    c: 400,
    beta: 700,
    fast_convergence: true,
};
pub const CUBIC: Algorithm = Algorithm::Cubic(Cubic::new(PARAMETERS));

/// the same without fast convergence: for a flow with no other traffic, and what the
/// analysis of the RFC's section 5 assumes
pub const CUBIC_ALONE: Algorithm = Algorithm::Cubic(Cubic::new(cubic::Config {
    fast_convergence: false,
    ..PARAMETERS
}));

/// Table 1, CUBIC with C of 0.4 at an RTT of 0.1 s: one packet in so many lost, and the
/// average window in segments
pub const TABLE_1: [(u64, u32); 7] = [
    (100, 12),
    (1_000, 38),
    (10_000, 187),
    (100_000, 1_054),
    (1_000_000, 5_926),
    (10_000_000, 33_325),
    (100_000_000, 187_400),
];

/// Table 2, the same at an RTT of 0.01 s
pub const TABLE_2: [(u64, u32); 7] = [
    (100, 12),
    (1_000, 38),
    (10_000, 120),
    (100_000, 379),
    (1_000_000, 1_200),
    (10_000_000, 5_926),
    (100_000_000, 33_325),
];
