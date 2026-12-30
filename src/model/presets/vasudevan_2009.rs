#![doc = include_str!("vasudevan-2009.md")]

use super::Source;
use crate::kernel::Duration;
use crate::model::Speed;
use crate::model::tcp::{Config, IdleRestart};

/// the paper
pub const SOURCE: Source = Source {
    name: "vasudevan-2009",
    title: "Vasudevan et al., Safe and Effective Fine-grained TCP Retransmissions for Datacenter Communication, SIGCOMM 2009",
    link: "https://www.pdl.cmu.edu/ftp/Storage/sigcomm147-vasudevan.pdf",
    notes: include_str!("vasudevan-2009.md"),
};

pub const SPEED: Speed = Speed::gbps(1);
/// of a full segment and its ACK
pub const BASE_RTT: Duration = Duration::from_us(100);
/// bytes of an output port of the switch, the packet on the wire among them
pub const BUFFER_SIZE: u64 = 33_000;
/// bytes that the client asks for at once
pub const BLOCK_SIZE: u64 = 1_000_000;
/// a server answers after up to this
pub const JITTER: Duration = Duration::from_us(20);

/// NewReno with a minimum RTO of `min_rto`, over connections that stay
pub const fn tcp(min_rto: Duration) -> Config {
    Config {
        persistent_connections: Some(IdleRestart::Rfc5681),
        ..Config::new(min_rto)
    }
}
