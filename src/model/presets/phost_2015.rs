#![doc = include_str!("phost-2015.md")]

use super::{Source, pfabric_2013};
use crate::kernel::Duration;
use crate::model::fastpass::{self, TIMESLOTS};
use crate::model::phost::Config;
use crate::model::port::Speed;
use crate::model::tcp;
use crate::model::workload::FlowSizeCdf;

/// the paper
pub const SOURCE: Source = Source {
    name: "phost-2015",
    title: "Gao et al., pHost: Distributed Near-Optimal Datacenter Transport Over Commodity Network Fabric, CoNEXT 2015",
    link: "https://doi.org/10.1145/2716281.2836086",
    notes: include_str!("phost-2015.md"),
};

/// for hosts at `port`
pub const fn phost(port: Speed) -> Config {
    let slot = port.time(MSS + HEADER as u64);
    Config {
        mss: MSS as u32,
        header: HEADER,
        control_size: HEADER,
        slot,
        expiry: Duration::from_ps(slot.as_ps() * 3 / 2),
        free_tokens: BDP,
        window: BDP,
        pause: slot.times(25),
        resend: slot.times(9),
        short: BDP,
        classes: [0, 1, 2],
    }
}

/// Fastpass as the paper compares with it, for hosts at `port`
pub const fn fastpass(port: Speed) -> fastpass::Config {
    fastpass::Config {
        mss: MSS as u32,
        header: HEADER,
        timeslot: Duration::from_ps(port.time(MSS + HEADER as u64).as_ps() * 17 / 16),
        batch: TIMESLOTS as u32,
        class: 1,
    }
}

/// pFabric in the authors' simulator
pub const PFABRIC: tcp::Config = tcp::Config {
    receive_window: Some(15),
    probe_after: None,
    ..pfabric_2013::PFABRIC
};

const HEADER: u32 = 40;
/// packets
const BDP: u32 = 8;

/// payload of a full packet, in which the distribution counts
const MSS: u64 = 1_460;

/// flow sizes in the data centers of Benson et al., IMC 2010
pub const IMC10: FlowSizeCdf<'static> = FlowSizeCdf::read(&[
    (MSS - 1, 0),
    (MSS, 5_000),
    (2 * MSS, 6_000),
    (3 * MSS, 7_000),
    (5 * MSS, 7_500),
    (7 * MSS, 8_000),
    (40 * MSS, 8_125),
    (72 * MSS, 8_250),
    (137 * MSS, 8_500),
    (267 * MSS, 9_000),
    (1_187 * MSS, 9_500),
    (2_107 * MSS, 10_000),
]);
