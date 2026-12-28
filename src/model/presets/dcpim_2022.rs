#![doc = include_str!("dcpim-2022.md")]

use super::Source;
use crate::kernel::Duration;
use crate::model::dcpim::Config;
use crate::model::port::Speed;

/// the paper
pub const SOURCE: Source = Source {
    name: "dcpim-2022",
    title: "Cai et al., dcPIM: Near-Optimal Proactive Datacenter Transport, SIGCOMM 2022",
    link: "https://doi.org/10.1145/3544216.3544235",
    notes: include_str!("dcpim-2022.md"),
};

/// leaves, spines, and hosts at a leaf: the shape `LeafSpine::new` takes
pub const SHAPE: (u32, u32, u32) = (9, 4, 16);
/// of a link to a host, and of one between a leaf and a spine
pub const SPEEDS: (Speed, Speed) = (Speed::gbps(100), Speed::gbps(400));
/// of a cable, with half of a switch or a host
pub const DELAY: Duration = Duration::from_ns(650);
/// bytes that a port holds
pub const QUEUE: u64 = 500_000;

pub const DCPIM: Config = Config {
    mss: 1_460,
    header: 40,
    control: 40,
    slot: Duration::from_ns(120),
    channels: 4,
    rounds: 4,
    round: Duration::from_ps(6_780_800),
    free: 49,
    window: 49,
    pause: Duration::from_ns(6_468),
    resend: Duration::from_ns(5_880),
    grace: Duration::from_ns(3_088),
    classes: &[7, 49, 343, 2_401, 16_807],
};
