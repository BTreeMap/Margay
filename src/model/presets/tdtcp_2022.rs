#![doc = include_str!("tdtcp-2022.md")]

use super::{Source, retcp_2020};
use crate::kernel::Duration;
use crate::model::port::Speed;
use crate::model::tcp::Config;

/// the paper
pub const SOURCE: Source = Source {
    name: "tdtcp-2022",
    title: "Chen et al., Time-division TCP for Reconfigurable Data Center Networks, SIGCOMM 2022",
    link: "https://doi.org/10.1145/3544216.3544254",
    notes: include_str!("tdtcp-2022.md"),
};

/// of a week. two racks have a circuit in one of them
pub const SLOTS: u64 = 7;
/// a circuit stays for a day. in the night before it there is none
pub const DAY: Duration = Duration::from_us(180);
pub const NIGHT: Duration = Duration::from_us(20);
pub const HOSTS_PER_RACK: u32 = 16;
pub const HOST_SPEED: Speed = Speed::gbps(40);

/// two networks, each a rate and a delay: across a circuit, and across one of the two links of
/// the packet network
pub type Networks = [(Speed, Duration); 2];

/// they differ in both
pub const BOTH: Networks = networks((100, 10), (10, 20));
pub const BANDWIDTH: Networks = networks((100, 10), (10, 5));
/// at 100 Gb/s, and at 10
pub const DELAY_FAST: Networks = networks((100, 10), (100, 20));
pub const DELAY_SLOW: Networks = networks((10, 10), (10, 20));

/// packets a rack holds for another, and from `RESIZE_AHEAD` before a circuit until it goes
pub const VOQ_PACKETS: usize = 16;
pub const RESIZED_VOQ_PACKETS: usize = 50;
pub const RESIZE_AHEAD: Duration = Duration::from_us(150);
/// packets from which a rack marks them for DCTCP
pub const MARKING_THRESHOLD: usize = 10;

pub const TCP: Config = retcp_2020::TCP;

const fn networks(circuit: (u64, u64), packet: (u64, u64)) -> Networks {
    [
        (Speed::gbps(circuit.0), Duration::from_us(circuit.1)),
        (Speed::gbps(packet.0), Duration::from_us(packet.1)),
    ]
}
