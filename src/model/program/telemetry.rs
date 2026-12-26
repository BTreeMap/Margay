//! in-band network telemetry (INT): every switch writes into a packet what its port looks
//! like as the packet leaves. the receiver sends it back

use super::{Hop, Program};
use crate::kernel::Time;
use crate::model::packet::Carried;
use crate::model::port::Speed;
use std::convert::Infallible;

/// what can take a hop's telemetry
pub trait Stamped {
    fn stamp(&mut self, hop: &Hop);
}

/// a transport that reads none
impl Stamped for () {
    #[inline(always)]
    fn stamp(&mut self, _: &Hop) {}
}

/// the program of a switch that stamps
#[derive(Clone, Copy, Default, Debug)]
pub struct Telemetry;

impl<H: Stamped> Program<H> for Telemetry {
    type Shim = ();
    type Message = Infallible;
    type Timer = Infallible;
    type Input = Infallible;
    type Record = Infallible;
    type Egress = ();

    const PORT_BY_PORT: bool = true;

    #[inline(always)]
    fn departs(_: &mut (), hop: &Hop, packet: &mut Carried<H, ()>) {
        packet.header.stamp(hop);
    }
}

/// what one switch wrote. simplified: in full, where HPCC's header rounds the time to 1 ns
/// in 24 bits, the queue to 80 bytes and the bytes sent to 128
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct Stamp {
    pub at: Time,
    pub sent: u64,
    pub queue: u32,
    /// picoseconds a byte
    byte: u32,
}

impl Stamp {
    pub fn speed(&self) -> Speed {
        Speed::per_byte(crate::kernel::Duration::from_ps(self.byte.into()))
    }
}

/// most switches on a path: the five of a fat tree
const HOPS: usize = 5;

/// the stamps of a path
#[derive(Clone, Copy, PartialEq, Eq, Hash, Default, Debug)]
pub struct Path {
    stamps: [Option<Stamp>; HOPS],
}

impl Path {
    pub fn stamps(&self) -> impl Iterator<Item = &Stamp> {
        self.stamps.iter().flatten()
    }
}

impl Stamped for Path {
    /// panics on a path of more than five switches
    fn stamp(&mut self, hop: &Hop) {
        let free = self.stamps.iter_mut().find(|stamp| stamp.is_none());
        *free.expect("a path of more than five switches") = Some(Stamp {
            at: hop.now,
            sent: hop.sent,
            queue: u32::try_from(hop.queue).unwrap_or(u32::MAX),
            byte: hop.speed.byte().as_ps() as u32,
        });
    }
}
