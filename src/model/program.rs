//! what a switch does beyond forwarding along shortest paths: load balancing, buffer
//! management, telemetry, messages from switch to switch. a program is to a switch what a
//! transport is to a host

pub mod abm;
pub mod bfc;
pub mod bolt;
pub mod conga;
pub mod conweave;
pub mod csig;
pub mod demand;
pub mod drill;
pub mod flowlet;
pub mod infiniflow;
pub mod linkguardian;
pub mod mmu;
pub mod scheduled;
pub mod telemetry;

use super::directory::{Destination, Source};
use super::packet::{Address, Connections, Headers, Packet, SwitchId};
use super::port::{Admission, Port, Speed};
use super::random::Random;
use crate::kernel::{Duration, Time};
use std::convert::Infallible;
use std::hash::Hash;
use std::marker::PhantomData;

/// the bottleneck on the path of a packet, as the switches' program measures it: its value,
/// and the port. any transport can read it, by `Nic::signal`
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct Signal {
    pub value: u64,
    pub switch: SwitchId,
    pub port: u32,
}

/// where in a switch a program runs. what it leaves out is not called
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
#[non_exhaustive]
pub enum Stages {
    None,
    /// `Program::egress` alone. the ports of a switch then run each on its own, which is faster
    Egress,
    /// all but `Program::dequeued`, for about 1% less time
    Pipelines,
    All,
}

impl Stages {
    pub(super) const fn port_by_port(self) -> bool {
        matches!(self, Stages::None | Stages::Egress)
    }

    pub(super) const fn has_egress(self) -> bool {
        !matches!(self, Stages::None)
    }

    pub(super) const fn has_dequeued(self) -> bool {
        matches!(self, Stages::All)
    }
}

/// every switch of a network runs a clone. what a switch knows goes to others in four ways:
/// in the `Shim` of each packet of a transport, to the switches after it. in `signal`, which
/// any transport can read. in a `Message` of its own, to the far end of a port. and where the
/// program is for one kind of header, such as `Program<hpcc::Header>`, in that header
pub trait Program<H>: Clone {
    type Shim: Hash + Clone + Default;
    type Message: Hash + Clone;
    type Timer: Hash + Clone;
    /// what it is given from outside the run
    type Input: Hash + Clone;
    type Record;
    /// of a port on the sending side, which `egress` keeps
    type PortState: Clone + Default;

    const STAGES: Stages = Stages::All;
    /// `false`: every packet takes the port of `Asic::forward`. a transport that has
    /// `Transport::SYMMETRIC_ROUTING` goes with no other program
    const PICKS_NEXT_HOPS: bool = true;
    /// `false`: entropy values are nothing to it. `Multipath::SourceRouting`, which uses them
    /// up, goes with no other program
    const FLOWS_BY_ENTROPY: bool = true;

    /// a packet of a transport to forward, from port `from`
    #[inline(always)]
    fn ingress<X: Asic<H, Self>>(&mut self, _from: u32, packet: PacketOf<H, Self>, asic: &mut X) {
        asic.forward(packet);
    }
    /// a message for this switch
    fn message<X: Asic<H, Self>>(&mut self, _from: Source, _message: Self::Message, _asic: &mut X) {
    }
    fn timer<X: Asic<H, Self>>(&mut self, _timer: Self::Timer, _asic: &mut X) {}
    fn input<X: Asic<H, Self>>(&mut self, _input: Self::Input, _asic: &mut X) {}
    /// a packet of `class` has left the queues of `port`, for the wire or lost with its link.
    /// those of a class come in the order in which they were sent to the port. a queue by rank
    /// has no such order, and does not tell what it drops for another packet
    fn dequeued<X: Asic<H, Self>>(&mut self, _port: u32, _class: u8, _asic: &mut X) {}
    /// `port` is idle, after `Asic::notify_idle`
    fn port_idle<X: Asic<H, Self>>(&mut self, _port: u32, _asic: &mut X) {}
    /// the link of `port` has gone down, or up before its time
    fn link_changed<X: Asic<H, Self>>(&mut self, _port: u32, _asic: &mut X) {}
    /// what `egress` starts with at `port` of `switch`
    fn port_state(&self, _switch: SwitchId, _port: u32) -> Self::PortState {
        Self::PortState::default()
    }
    /// a packet goes on the wire
    #[inline(always)]
    fn egress(_: &mut Self::PortState, _hop: &Hop, _header: &mut H, _shim: &mut Self::Shim) {}
    /// `Nic::signal` at a host, for a packet that came with `shim`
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

/// in a network whose switches run `S`
pub type HeadersOf<H, S> = Headers<H, <S as Program<H>>::Shim, <S as Program<H>>::Message>;
pub type PacketOf<H, S> = Packet<HeadersOf<H, S>>;

/// a port as a packet leaves it
#[derive(Clone, Copy, Debug)]
#[non_exhaustive]
pub struct Hop {
    pub now: Time,
    pub port: u32,
    pub speed: Speed,
    /// traffic class of the packet, and its bytes
    pub class: u8,
    pub bytes: u32,
    /// a switch has trimmed it, here or before
    pub trimmed: bool,
    /// bytes queued behind the packet
    pub queue_length: u64,
    /// bytes the port sent before the packet, as in `PortCounters`
    pub tx_bytes: u64,
}

impl Hop {
    /// zero but for these: a test of a program sets what it looks at
    pub fn new(now: Time, port: u32, speed: Speed) -> Hop {
        Hop {
            now,
            port,
            speed,
            class: 0,
            bytes: 0,
            trimmed: false,
            queue_length: 0,
            tx_bytes: 0,
        }
    }
}

/// what a program may do during one call. a port number the switch does not have panics
pub trait Asic<H, S: Program<H>> {
    fn now(&self) -> Time;
    /// the one that runs the program
    fn switch(&self) -> SwitchId;
    /// the ports on the shortest paths to `dst`. where it attaches here, that port
    fn next_hops(&self, dst: Address) -> &[u32];
    fn ports(&self) -> &[Port];
    fn port_state(&self, port: u32) -> &S::PortState;
    /// sends `packet` on as a switch without a program does
    fn forward(&mut self, packet: PacketOf<H, S>);
    /// the port that `forward` picks for `packet`. a source route loses a step by it
    fn route(&mut self, packet: &mut PacketOf<H, S>) -> Option<u32>;
    fn send(&mut self, port: u32, packet: PacketOf<H, S>) -> Admission;
    /// `send`, with a threshold on the queue of the packet's class: a packet with which it
    /// would hold more bytes is trimmed or dropped, as where it is full
    fn send_within(&mut self, port: u32, packet: PacketOf<H, S>, threshold: u64) -> Admission;
    /// pauses `class` at the far end of `port` until `resume`
    fn pause(&mut self, port: u32, class: u8);
    fn resume(&mut self, port: u32, class: u8);
    /// bytes left of the buffer that the queues share, if they share one
    fn free_buffer(&self) -> Option<u64>;
    /// the packet ends here: there is no room for it, or no route
    fn drop(&mut self, packet: PacketOf<H, S>);
    fn unroutable(&mut self, packet: PacketOf<H, S>);
    /// a packet of the switch's own, to the transport of host `packet.dst`
    fn originate(&mut self, packet: Packet<H>);
    /// a packet of `bytes` with `message`. it can be lost, and nothing sends it again
    fn send_message(
        &mut self,
        to: impl Into<Destination>,
        class: u8,
        bytes: u32,
        message: S::Message,
    );
    /// a command to an optical circuit switch. to one at the far end of a port it goes ahead of
    /// what is queued, and to another as a packet of class 0
    fn connect(&mut self, ocs: impl Into<Destination>, connections: Connections);
    /// asks for `Program::port_idle` once `port` has sent everything. nothing comes of it if
    /// it has already
    fn notify_idle(&mut self, port: u32);
    fn timer(&mut self, delay: Duration, timer: S::Timer);
    fn random(&mut self) -> &mut Random;
    fn record(&mut self, record: impl Fn() -> S::Record);
}

/// no program: a switch that only forwards
impl<H> Program<H> for () {
    type Shim = ();
    type Message = Infallible;
    type Timer = Infallible;
    type Input = Infallible;
    type Record = Infallible;
    type PortState = ();

    const STAGES: Stages = Stages::None;
    const PICKS_NEXT_HOPS: bool = false;
    const FLOWS_BY_ENTROPY: bool = false;
}

/// a switch that only forwards, where hosts send messages `M` to each other
#[derive(Clone, Copy, Default, Debug)]
pub struct Forwarding<M>(PhantomData<fn() -> M>);

impl<M> Forwarding<M> {
    pub const fn new() -> Forwarding<M> {
        Forwarding(PhantomData)
    }
}

impl<H, M: Clone + Hash> Program<H> for Forwarding<M> {
    type Shim = ();
    type Message = M;
    type Timer = Infallible;
    type Input = Infallible;
    type Record = Infallible;
    type PortState = ();

    const STAGES: Stages = Stages::None;
    const PICKS_NEXT_HOPS: bool = false;
    const FLOWS_BY_ENTROPY: bool = false;
}
