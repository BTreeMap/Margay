#![doc = include_str!("enachescu-2006.md")]

use super::Source;
use crate::kernel::Duration;
use crate::model::tcp::{Config, Pacing};

/// the paper
pub const SOURCE: Source = Source {
    name: "enachescu-2006",
    title: "Enachescu, Ganjali, Goel, McKeown and Roughgarden, Routers with Very Small Buffers, INFOCOM 2006",
    link: "https://doi.org/10.1109/INFOCOM.2006.240",
    notes: include_str!("enachescu-2006.md"),
};

/// bytes of a packet
pub const PACKET: u64 = 1_000;
/// average
pub const RTT: Duration = Duration::from_ms(100);

/// Reno that has at most 32 packets in flight
pub const RENO: Config = Config {
    mss: 960,
    header: 40,
    receive_window: Some(32),
    ..Config::new(Duration::from_s(1), None)
};

/// the same, a window evenly over an RTT
pub const PACED: Config = Config {
    pacing: Some(Pacing {
        slow_start: 100,
        avoidance: 100,
    }),
    ..RENO
};
