#![doc = include_str!("linux-6.18.md")]

use super::Source;
use crate::kernel::Duration;
use crate::model::tcp::{Config, Dctcp, Shrink};

/// the kernel
pub const SOURCE: Source = Source {
    name: "linux-6.18",
    title: "Linux 6.18, net/ipv4 and include/net/tcp.h",
    link: "https://github.com/torvalds/linux/tree/v6.18",
    notes: include_str!("linux-6.18.md"),
};

/// DCTCP as `tcp_dctcp.c` and `tcp_input.c` have it
pub const DCTCP: Dctcp = Dctcp {
    gain: 4,
    start: 1_024,
    shrink: Shrink::Spread,
    least: 2,
};

/// TCP without DCTCP: a first window of 10 segments, a patience of 200 ms at least, and
/// a lone segment answered after 40 ms
pub const TCP: Config = Config {
    window: 10,
    delayed: Some(Duration::from_ms(40)),
    ..Config::new(Duration::from_ms(200), None)
};

/// TCP with DCTCP
pub const TCP_DCTCP: Config = Config {
    dctcp: Some(DCTCP),
    ..TCP
};
