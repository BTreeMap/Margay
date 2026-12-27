//! in-band network telemetry (INT): every switch adds metadata to a packet, what its port
//! looks like as the packet leaves. the receiver sends it back

use super::{Hop, Program};
use crate::kernel::{Duration, Time};
use crate::model::port::Speed;
use crate::rapid;
use std::convert::Infallible;
use std::num::NonZeroU32;

/// a header with room for telemetry
pub trait TelemetryHeader {
    /// `port` is a number of its own for each port of the network
    fn add_hop(&mut self, port: u64, hop: &Hop);
}

/// one without
impl TelemetryHeader for () {
    #[inline(always)]
    fn add_hop(&mut self, _: u64, _: &Hop) {}
}

#[derive(Clone, Copy, Default, Debug)]
pub struct Telemetry;

impl<H: TelemetryHeader> Program<H> for Telemetry {
    type Shim = ();
    type Message = Infallible;
    type Timer = Infallible;
    type Input = Infallible;
    type Record = Infallible;
    /// the number of the port
    type Egress = u64;

    const PORT_BY_PORT: bool = true;

    fn egress(&self, switch: u32, port: u32) -> u64 {
        rapid::hash(&[switch.into(), port.into()], 0)
    }

    #[inline(always)]
    fn departs(port: &mut u64, hop: &Hop, header: &mut H, _: &mut ()) {
        header.add_hop(*port, hop);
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
    byte: NonZeroU32,
}

impl HopMetadata {
    pub fn speed(&self) -> Speed {
        Speed::per_byte(Duration::from_ps(self.byte.get().into()))
    }
}

/// most switches on a path: the five of a fat tree
const HOPS: usize = 5;

/// what the switches of a path add, in order
#[derive(Clone, Copy, PartialEq, Eq, Hash, Default, Debug)]
pub struct PathMetadata {
    /// pathID: the exclusive or of the numbers of its ports
    path: u64,
    hops: [Option<HopMetadata>; HOPS],
}

impl PathMetadata {
    pub fn hops(&self) -> impl Iterator<Item = &HopMetadata> {
        self.hops.iter().flatten()
    }

    /// each hop as this packet found it, and as `before` did. none if that took another path,
    /// or was not before
    pub fn since<'a>(
        &'a self,
        before: &'a PathMetadata,
    ) -> Option<impl Iterator<Item = (&'a HopMetadata, &'a HopMetadata)>> {
        let pairs = || self.hops().zip(before.hops());
        let later = || pairs().all(|(now, before)| now.time > before.time);
        (self.path == before.path && later()).then(pairs)
    }
}

impl TelemetryHeader for PathMetadata {
    /// panics on a path of more than five switches
    fn add_hop(&mut self, port: u64, hop: &Hop) {
        self.path ^= port;
        let free = self.hops.iter_mut().find(|hop| hop.is_none());
        let byte = NonZeroU32::new(hop.speed.byte().as_ps() as u32);
        *free.expect("a path of more than five switches") = Some(HopMetadata {
            time: hop.now,
            tx_bytes: hop.tx_bytes,
            queue_length: u32::try_from(hop.queue_length).unwrap_or(u32::MAX),
            byte: byte.expect("a byte takes 1 ps at least"),
        });
    }
}
