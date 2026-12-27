#![doc = include_str!("homa-2018.md")]

use super::Source;
use crate::kernel::Duration;
use crate::model::homa::Config;
use crate::model::port::{Link, Speed};
use std::sync::Arc;

/// the paper
pub const SOURCE: Source = Source {
    name: "homa-2018",
    title: "Montazeri et al., Homa: A Receiver-Driven Low-Latency Transport Protocol Using Network Priorities, SIGCOMM 2018",
    link: "https://doi.org/10.1145/3230543.3230564",
    notes: include_str!("homa-2018.md"),
};

/// racks, aggregation switches, and hosts in a rack: the shape `LeafSpine::new` takes
pub const SHAPE: (u32, u32, u32) = (9, 4, 16);

const fn link(gbps: u64, ns: u64) -> Link {
    Link {
        preamble: 8,
        ifg: 12,
        ..Link::new(Speed::gbps(gbps), Duration::from_ns(ns))
    }
}

/// half of what software and NICs take of the way from host to host, and half of a switch
pub const HOST_LINK: Link = link(10, 875);
/// one switch
pub const FABRIC_LINK: Link = link(40, 250);

/// how many of the eight classes are for scheduled packets, for workloads W1 to W5
pub const SCHEDULED: [u8; 5] = [1, 3, 4, 7, 7];

/// with one class for unscheduled packets, until `Config::balance` divides them for a workload
pub fn homa(scheduled: u8) -> Config {
    Config {
        mss: 1_442,
        header: 76,
        control: 64,
        rtt_bytes: 9_328,
        cutoffs: Arc::default(),
        by_bytes_left: false,
        scheduled,
        resend: Some(Duration::from_ms(2)),
    }
}
