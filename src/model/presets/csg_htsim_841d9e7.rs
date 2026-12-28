#![doc = include_str!("csg-htsim-841d9e7.md")]

use super::Source;
use crate::kernel::Duration;
use crate::model::Rate;
use crate::model::port::Speed;
use crate::model::roce::swift::FlowScaling;
use crate::model::tcp::{self, Recovery};
use crate::model::{ndp, roce};

/// the simulator
pub const SOURCE: Source = Source {
    name: "csg-htsim-841d9e7",
    title: "csg-htsim at commit 841d9e7: NDP, Swift, TCP and MPTCP",
    link: "https://github.com/Broadcom/csg-htsim/tree/841d9e7",
    notes: include_str!("csg-htsim-841d9e7.md"),
};

/// packets a queue of a switch holds
pub const QUEUE: u64 = 15;

/// NDP on links of `speed`: packets of 9,000 bytes, headers of 64, a first
/// window of 15 packets, and pulls at 99% of the link
pub const fn ndp(speed: Speed) -> ndp::Config {
    let pull_interval = Duration::from_ps(speed.time(9_000 + 64).as_ps() * 100 / 99);
    ndp::Config {
        mss: 9_000,
        header: 64,
        initial_window: 15,
        pull_interval,
        class: 1,
    }
}

/// NewReno, for MPTCP too. data in class 1 and ACKs in class 0
pub const TCP: tcp::Config = tcp::Config {
    mss: 1_460,
    header: 40,
    initial_window: 10,
    recovery: Recovery::NewReno,
    class: 1,
    ..tcp::Config::new(Duration::from_ms(250), None)
};

/// packets of 4,000 bytes in all, an ACK of 40 for each
pub const SWIFT: roce::Config = roce::Config {
    mss: 4_000,
    header: 0,
    ack_size: 40,
    class: 0,
    classes: 1,
    ack_class: 0,
    ack_every: 1,
    nack_interval: Duration::MAX,
    cnp_with_nack: false,
    rto: None,
    irn: None,
    reschedule: true,
};

/// Swift with a base target of 20 us on links of `line_rate`. all but the target is that
/// simulator's guess, by its own comments
pub fn swift(line_rate: Rate) -> roce::swift::Config {
    let base = Duration::from_us(20);
    // 6.55 parts of the base target. there it is for each link, one more than switches
    let hop_target = Duration::from_ps(3_053_435);
    roce::swift::Config {
        line_rate,
        mss: SWIFT.mss,
        packet: SWIFT.mss,
        initial_window: 15.0,
        additive_increase: 1.0,
        decrease_factor: 0.8,
        max_decrease: 0.5,
        min_cwnd: 0.002_5,
        max_cwnd: 1_000.0,
        base_target: base + hop_target,
        hop_target,
        flow_scaling: Some(FlowScaling {
            range: base.times(5),
            min_cwnd: 0.1,
            max_cwnd: 100.0,
        }),
    }
}
