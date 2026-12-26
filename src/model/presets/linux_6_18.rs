#![doc = include_str!("linux-6.18.md")]

use super::Source;
use crate::kernel::Duration;
use crate::model::tcp::{Algorithm, Config, Dctcp, Increase, Reduction, Reno};

/// the kernel
pub const SOURCE: Source = Source {
    name: "linux-6.18",
    title: "Linux 6.18, net/ipv4 and include/net/tcp.h",
    link: "https://github.com/torvalds/linux/tree/v6.18",
    notes: include_str!("linux-6.18.md"),
};

/// DCTCP as `tcp_dctcp.c` and `tcp_input.c` have it
pub const DCTCP: Dctcp = Dctcp {
    shift_g: 4,
    initial_alpha: 1_024,
    reduction: Reduction::Prr,
    min_cwnd: 2,
};

/// TCP without DCTCP: a first window of 10 segments, a patience of 200 ms at least, a
/// lone segment answered after 40 ms, and growth by every segment acknowledged. with
/// `RENO` it is Linux's `reno`
pub const TCP: Config = Config {
    initial_window: 10,
    delayed_ack: Some(Duration::from_ms(40)),
    abc_limit: u32::MAX,
    ..Config::new(Duration::from_ms(200), None)
};

/// `tcp_reno_cong_avoid`: a segment once cwnd is acknowledged, the count starting again
/// when cwnd is reduced
pub const RENO: Algorithm = Algorithm::Reno(Reno::new(Increase::PerWindow { restart: true }));

/// TCP with DCTCP
pub const TCP_DCTCP: Config = Config {
    dctcp: Some(DCTCP),
    ..TCP
};
