//! in-band network telemetry (INT): every switch adds metadata to a packet, what its port
//! looks like as the packet leaves. the receiver sends it back

use super::{Hop, Program};
use crate::kernel::Time;
use crate::model::port::Speed;
use std::convert::Infallible;

/// a header with room for telemetry
pub trait TelemetryHeader {
    fn add_hop(&mut self, hop: &Hop);
}

/// one without
impl TelemetryHeader for () {
    #[inline(always)]
    fn add_hop(&mut self, _: &Hop) {}
}

#[derive(Clone, Copy, Default, Debug)]
pub struct Telemetry;

impl<H: TelemetryHeader> Program<H> for Telemetry {
    type Shim = ();
    type Message = Infallible;
    type Timer = Infallible;
    type Input = Infallible;
    type Record = Infallible;
    type Egress = ();

    const PORT_BY_PORT: bool = true;

    #[inline(always)]
    fn departs(_: &mut (), hop: &Hop, header: &mut H, _: &mut ()) {
        header.add_hop(hop);
    }
}

/// what one switch adds. simplified: in full, where HPCC's header rounds the time to 1 ns
/// in 24 bits, the queue length to 80 bytes and the bytes sent to 128
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct HopMetadata {
    pub time: Time,
    pub tx_bytes: u64,
    pub queue_length: u32,
    /// picoseconds a byte
    byte: u32,
}

impl HopMetadata {
    pub fn speed(&self) -> Speed {
        Speed::per_byte(crate::kernel::Duration::from_ps(self.byte.into()))
    }
}

/// most switches on a path: the five of a fat tree
const HOPS: usize = 5;

/// what the switches of a path add, in order
#[derive(Clone, Copy, PartialEq, Eq, Hash, Default, Debug)]
pub struct PathMetadata {
    hops: [Option<HopMetadata>; HOPS],
}

impl PathMetadata {
    pub fn hops(&self) -> impl Iterator<Item = &HopMetadata> {
        self.hops.iter().flatten()
    }
}

impl TelemetryHeader for PathMetadata {
    /// panics on a path of more than five switches
    fn add_hop(&mut self, hop: &Hop) {
        let free = self.hops.iter_mut().find(|hop| hop.is_none());
        *free.expect("a path of more than five switches") = Some(HopMetadata {
            time: hop.now,
            tx_bytes: hop.tx_bytes,
            queue_length: u32::try_from(hop.queue_length).unwrap_or(u32::MAX),
            byte: hop.speed.byte().as_ps() as u32,
        });
    }
}
