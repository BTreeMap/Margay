#![doc = include_str!("dctcp-2010.md")]

use super::Source;
use crate::kernel::Duration;
use crate::model::port::{MarkAt, Marking};
use crate::model::tcp::{Dctcp, Reduction};

/// the paper
pub const SOURCE: Source = Source {
    name: "dctcp-2010",
    title: "Alizadeh et al., Data Center TCP (DCTCP), SIGCOMM 2010",
    link: "https://doi.org/10.1145/1851275.1851192",
    notes: include_str!("dctcp-2010.md"),
};

/// the sender
pub const DCTCP: Dctcp = Dctcp {
    shift_g: 4,
    initial_alpha: 0,
    reduction: Reduction::Immediate,
    min_cwnd: 1,
};

/// a queue of a port of 1 Gb/s: a packet that finds more than 20 of 1,500 bytes is marked
pub const MARKING_1G: Marking = mark(20);

/// a queue of a port of 10 Gb/s: more than 65
pub const MARKING_10G: Marking = mark(65);

/// the least patience of a sender in the paper's experiments
pub const MIN_RTO: Duration = Duration::from_ms(10);

const fn mark(packets: u64) -> Marking {
    Marking {
        kmin: packets * 1_500,
        kmax: packets * 1_500,
        pmax: Marking::ALWAYS,
        at: MarkAt::Enqueue,
        last_hop: true,
    }
}
