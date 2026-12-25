#![doc = include_str!("ns-3.49.md")]

use super::Source;
use crate::kernel::Duration;
use crate::model::tcp::{Config, Dctcp, Growth, Shrink};

/// the release
pub const SOURCE: Source = Source {
    name: "ns-3.49",
    title: "ns-3, release 3.49, src/internet/model",
    link: "https://github.com/nsnam/ns-3-dev-git/tree/ns-3.49",
    notes: include_str!("ns-3.49.md"),
};

/// DCTCP as `TcpDctcp` has it by default, as far as margay can say it
pub const DCTCP: Dctcp = Dctcp {
    gain: 4,
    start: 1_024,
    shrink: Shrink::Spread,
    least: 1,
};

/// the timers and the first window of a TCP socket
pub const TCP: Config = Config {
    window: 10,
    delayed: Some(Duration::from_ms(200)),
    abc: u32::MAX,
    growth: Growth::Stepped { restart: false },
    ..Config::new(Duration::from_s(1), None)
};

/// TCP with DCTCP
pub const TCP_DCTCP: Config = Config {
    dctcp: Some(DCTCP),
    ..TCP
};
