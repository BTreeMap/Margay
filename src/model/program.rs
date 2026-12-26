//! what a switch does beyond forwarding along shortest paths: load balancing, telemetry,
//! messages from switch to switch. a program is to a switch what a transport is to a host

pub mod conga;
pub mod csig;
pub mod demand;
pub mod drill;
pub mod flowlet;
pub mod scheduled;
pub mod telemetry;

use super::packet::{Address, Carried, Connections, Packet, Payload};
use super::port::{Port, Speed};
use super::random::Random;
use crate::kernel::{Duration, Time};
use std::convert::Infallible;
use std::hash::Hash;

/// what switches say to a host whatever its transport is: the worst value of one measure
/// along the way of a packet, and the port it was found at
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct Signal {
    pub value: u64,
    pub switch: u32,
    pub port: u32,
}

/// every switch of a network runs a clone. four ways to tell others what a switch knows:
/// `Shim` goes with each packet of a transport and is for the switches behind, `signal`
/// gives every transport the gist of it, `Message` is a packet of its own to the far end of a
/// port, and a program for one kind of header, such as `Program<hpcc::Header>`, writes what
/// the receiving host reads
pub trait Program<H>: Clone {
    type Shim: Hash + Clone + Default;
    type Message: Hash + Clone;
    type Timer: Hash + Clone;
    /// what it is given from outside the run
    type Input: Hash + Clone;
    type Record;
    /// state per port on the sending side, which `departs` keeps
    type Egress: Clone + Default;

    /// it does nothing but `departs`. the ports of a switch then run each on its own, which
    /// is faster
    const PORT_BY_PORT: bool = false;

    /// a packet of a transport to forward, from port `from`
    #[inline(always)]
    fn packet<X: Asic<H, Self>>(&mut self, _from: u32, packet: PacketOf<H, Self>, asic: &mut X) {
        asic.forward(packet);
    }
    /// a message from the far end of port `from`
    fn message<X: Asic<H, Self>>(&mut self, _from: u32, _message: Self::Message, _asic: &mut X) {}
    fn timer<X: Asic<H, Self>>(&mut self, _timer: Self::Timer, _asic: &mut X) {}
    fn input<X: Asic<H, Self>>(&mut self, _input: Self::Input, _asic: &mut X) {}
    /// `port` is idle, after `Asic::notify_idle`
    fn port_idle<X: Asic<H, Self>>(&mut self, _port: u32, _asic: &mut X) {}
    /// the link of `port` has gone down, or up before its time
    fn link_changed<X: Asic<H, Self>>(&mut self, _port: u32, _asic: &mut X) {}
    /// what `departs` starts with at `port` of `switch`
    fn egress(&self, _switch: u32, _port: u32) -> Self::Egress {
        Self::Egress::default()
    }
    /// a packet goes on the wire
    #[inline(always)]
    fn departs(_egress: &mut Self::Egress, _hop: &Hop, _packet: &mut Carried<H, Self::Shim>) {}
    /// what a host hears with a packet that came with `shim`
    #[inline(always)]
    fn signal(_shim: &Self::Shim) -> Option<Signal> {
        None
    }
    /// the shim of a host's answer to a packet that came with `shim`
    #[inline(always)]
    fn reflect(_shim: &Self::Shim) -> Self::Shim {
        Self::Shim::default()
    }
}

/// what a packet carries in a network whose switches run `S`
pub type PayloadOf<H, S> = Payload<Carried<H, <S as Program<H>>::Shim>, <S as Program<H>>::Message>;
pub type PacketOf<H, S> = Packet<PayloadOf<H, S>>;

/// a port as a packet leaves it
#[derive(Clone, Copy, Debug)]
pub struct Hop {
    pub now: Time,
    pub port: u32,
    pub speed: Speed,
    /// bytes of the packet
    pub bytes: u32,
    /// a switch has trimmed it, here or before
    pub trimmed: bool,
    /// bytes queued behind the packet
    pub queue: u64,
    /// bytes the port sent before the packet
    pub sent: u64,
}

/// what a program may do during one call. a port number the switch does not have panics
pub trait Asic<H, S: Program<H>> {
    fn now(&self) -> Time;
    /// number of the switch
    fn number(&self) -> u32;
    /// the ports on the shortest paths to `dst`. where it attaches here, that port
    fn next_hops(&self, dst: Address) -> &[u32];
    fn ports(&self) -> &[Port<PayloadOf<H, S>>];
    fn egress(&self, port: u32) -> &S::Egress;
    /// sends `packet` on as a switch without a program does
    fn forward(&mut self, packet: PacketOf<H, S>);
    fn send(&mut self, port: u32, packet: PacketOf<H, S>);
    /// the packet ends here: there is no room for it, or no route
    fn drop(&mut self, packet: PacketOf<H, S>);
    fn unroutable(&mut self, packet: PacketOf<H, S>);
    /// a packet of `bytes` with `message`, to what is at the far end of `port`
    fn tell(&mut self, port: u32, class: u8, bytes: u32, message: S::Message);
    /// a command to the optical circuit switch at the far end of `port`. it goes ahead of
    /// what is queued
    fn connect(&mut self, port: u32, connections: Connections);
    /// asks for `Program::port_idle` once `port` has sent everything
    fn notify_idle(&mut self, port: u32);
    fn timer(&mut self, delay: Duration, timer: S::Timer);
    fn random(&mut self) -> &mut Random;
    fn record(&mut self, record: impl Fn() -> S::Record);
}

/// no program
impl<H> Program<H> for () {
    type Shim = ();
    type Message = Infallible;
    type Timer = Infallible;
    type Input = Infallible;
    type Record = Infallible;
    type Egress = ();

    const PORT_BY_PORT: bool = true;
}
