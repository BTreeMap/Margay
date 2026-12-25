#![doc = include_str!("ns-3.49.md")]

use super::Source;
use crate::kernel::Duration;
use crate::model::tcp::{Config, Dctcp, Increase, Reduction};

/// the release
pub const SOURCE: Source = Source {
    name: "ns-3.49",
    title: "ns-3, release 3.49, src/internet/model",
    link: "https://github.com/nsnam/ns-3-dev-git/tree/ns-3.49",
    notes: include_str!("ns-3.49.md"),
};

/// DCTCP as `TcpDctcp` has it by default, as far as margay can say it
pub const DCTCP: Dctcp = Dctcp {
    shift_g: 4,
    initial_alpha: 1_024,
    reduction: Reduction::Prr,
    min_cwnd: 1,
};

/// the timers and the first window of a TCP socket
pub const TCP: Config = Config {
    initial_window: 10,
    delayed_ack: Some(Duration::from_ms(200)),
    abc_limit: u32::MAX,
    increase: Increase::PerWindow { restart: false },
    ..Config::new(Duration::from_s(1), None)
};

/// TCP with DCTCP
pub const TCP_DCTCP: Config = Config {
    dctcp: Some(DCTCP),
    ..TCP
};
