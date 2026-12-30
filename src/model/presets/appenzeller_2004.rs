#![doc = include_str!("appenzeller-2004.md")]

use super::Source;
use crate::kernel::Duration;
use crate::model::Speed;

/// the paper
pub const SOURCE: Source = Source {
    name: "appenzeller-2004",
    title: "Appenzeller, Keslassy and McKeown, Sizing Router Buffers, SIGCOMM 2004",
    link: "https://doi.org/10.1145/1015467.1015499",
    notes: include_str!("appenzeller-2004.md"),
};

/// 155 Mb/s, with a byte in a whole number of ps
pub const SPEED: Speed = Speed::per_byte(Duration::from_ps(51_613));

/// bytes of a packet
pub const PACKET_SIZE: u64 = 1_500;

/// packets a round trip of the link holds: RTT x C
pub const BDP_PACKETS: u64 = 1_291;

/// the least a sender waits for an acknowledgement: ns-2's default from 2001
pub const MIN_RTO: Duration = Duration::from_s(1);

/// a row of the paper's table for a link card of 155 Mb/s
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Row {
    /// long TCP flows
    pub flows: u32,
    /// the buffer, in times RTT x C / sqrt(flows)
    pub times: f64,
    /// the buffer, in packets
    pub packets: u64,
    /// percent of the link used: the least the paper's model allows
    pub model: f64,
    /// in ns-2
    pub ns2: f64,
    /// on the router
    pub router: f64,
}

const fn row(flows: u32, times: f64, packets: u64, used: (f64, f64, f64)) -> Row {
    Row {
        flows,
        times,
        packets,
        model: used.0,
        ns2: used.1,
        router: used.2,
    }
}

/// the table of the paper's Section 5.2
pub const TABLE: [Row; 16] = [
    row(100, 0.5, 64, (96.9, 94.7, 94.9)),
    row(100, 1.0, 129, (99.9, 99.3, 98.1)),
    row(100, 2.0, 258, (100.0, 99.9, 99.8)),
    row(100, 3.0, 387, (100.0, 99.8, 99.7)),
    row(200, 0.5, 46, (98.8, 97.0, 98.6)),
    row(200, 1.0, 91, (99.9, 99.2, 99.7)),
    row(200, 2.0, 182, (100.0, 99.8, 99.8)),
    row(200, 3.0, 273, (100.0, 100.0, 99.8)),
    row(300, 0.5, 37, (99.5, 98.6, 99.6)),
    row(300, 1.0, 74, (100.0, 99.3, 99.8)),
    row(300, 2.0, 148, (100.0, 99.9, 99.8)),
    row(300, 3.0, 222, (100.0, 100.0, 100.0)),
    row(400, 0.5, 32, (99.7, 99.2, 99.5)),
    row(400, 1.0, 64, (100.0, 99.8, 100.0)),
    row(400, 2.0, 128, (100.0, 100.0, 100.0)),
    row(400, 3.0, 192, (100.0, 100.0, 99.9)),
];
