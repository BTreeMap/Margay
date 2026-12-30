#![doc = include_str!("dcpim-2022.md")]

use super::Source;
use crate::kernel::Duration;
use crate::model::dcpim::Config;
use crate::model::leaf_spine::LeafSpine;
use crate::model::port::{Link, Queue, Speed};

/// the paper
pub const SOURCE: Source = Source {
    name: "dcpim-2022",
    title: "Cai et al., dcPIM: Near-Optimal Proactive Datacenter Transport, SIGCOMM 2022",
    link: "https://doi.org/10.1145/3544216.3544235",
    notes: include_str!("dcpim-2022.md"),
};

pub const FABRIC: LeafSpine = LeafSpine {
    leaves: 9,
    spines: 4,
    hosts_per_leaf: 16,
    planes: 1,
    latency: Duration::ZERO,
    host_link: Link::new(Speed::gbps(100), DELAY),
    fabric_link: Link::new(Speed::gbps(400), DELAY),
    switch_queues: &[Queue::new(QUEUE_SIZE); 7],
    host_queues: &[Queue::new(QUEUE_SIZE); 7],
};
/// of a cable, with half of a switch or a host
const DELAY: Duration = Duration::from_ns(650);
/// bytes that a port holds
pub const QUEUE_SIZE: u64 = 500_000;

pub const DCPIM: Config = Config {
    mss: 1_460,
    header: 40,
    control_size: 40,
    slot: Duration::from_ns(120),
    channels: 4,
    rounds: 4,
    round: Duration::from_ps(6_780_800),
    short: 49,
    window: 49,
    pause: Duration::from_ns(6_468),
    resend: Duration::from_ns(5_880),
    grace: Duration::from_ns(3_088),
    classes: &[7, 49, 343, 2_401, 16_807],
};
