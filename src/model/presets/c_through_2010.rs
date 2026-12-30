#![doc = include_str!("c-through-2010.md")]

use super::Source;
use crate::kernel::Duration;
use crate::model::port::Speed;

/// the paper
pub const SOURCE: Source = Source {
    name: "c-through-2010",
    title: "Wang et al., c-Through: Part-time Optics in Data Centers, SIGCOMM 2010",
    link: "https://www.cs.princeton.edu/courses/archive/fall10/cos597B/papers/cthrough-sigcomm10.pdf",
    notes: include_str!("c-through-2010.md"),
};

/// of a host, and of a circuit as one host sees it
pub const HOST_SPEED: Speed = Speed::per_byte(Duration::from_ns(8));
/// of the packet switches between two racks, oversubscribed 40:1
pub const PACKET_SPEED: Speed = Speed::per_byte(Duration::from_ns(80));
/// no light while a circuit moves
pub const RECONFIGURATION: Duration = Duration::from_ms(10);
/// between two choices of circuits
pub const PERIOD: Duration = Duration::from_s(1);
