#![doc = include_str!("bfc-2022.md")]

use super::{Source, hpcc_2019};
use crate::kernel::Duration;
use crate::model::buffer::Buffer;
use crate::model::port::{Link, Queue, Speed};
use crate::model::program::bfc;
use crate::model::roce;
use std::num::NonZeroU32;

/// the paper
pub const SOURCE: Source = Source {
    name: "bfc-2022",
    title: "Goyal et al., Backpressure Flow Control, NSDI 2022",
    link: "https://www.usenix.org/conference/nsdi22/presentation/goyal",
    notes: include_str!("bfc-2022.md"),
};

/// leaves, spines, and hosts under each leaf
pub const SHAPE: (u32, u32, u32) = (8, 8, 16);
pub const LINK: Link = Link::new(Speed::gbps(100), Duration::from_us(1));
/// of the longest path
pub const BASE_RTT: Duration = Duration::from_us(8);
/// of a switch
pub const BUFFER: Buffer = Buffer::new(12_000_000);

const HOP_RTT: Duration = Duration::from_us(2);
/// of a port, one of them for ACKs
const QUEUES: usize = 32;

/// class 0 goes first. the others share the link by deficit round robin
pub const fn queues(packet: u32) -> [Queue; QUEUES] {
    let mut queues = [Queue::new(u64::MAX); QUEUES];
    let mut class = 1;
    while class < QUEUES {
        queues[class].quantum = NonZeroU32::new(packet);
        class += 1;
    }
    queues
}

pub const SWITCH: bfc::Config = bfc::Config {
    first: 1,
    threshold: HOP_RTT,
    pause_single: true,
    sticky: Duration::from_us(4),
    entries: 100 * QUEUES,
};

/// go-back-N. a flow is in one of the 31 queues of its host's NIC
pub const ROCE: roce::Config = roce::Config {
    classes: QUEUES as u8 - 1,
    ..hpcc_2019::roce(48, 60, false, true)
};
