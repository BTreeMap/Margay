//! packet networks on the kernel: packets, ports, switches, hosts, transports

mod fat_tree;
mod host;
mod leaf_spine;
pub mod ndp;
mod network;
mod ocs;
pub mod open_loop;
mod packet;
mod port;
pub mod presets;
mod random;
mod switch;
pub mod tcp;
pub mod workload;

pub use fat_tree::FatTree;
pub use host::{Host, Nic, Transport};
pub use leaf_spine::LeafSpine;
pub use ndp::Ndp;
pub use network::{Built, Network, NetworkError, OcsId, PortOf, SwitchId};
pub use ocs::{Fiber, Ocs, OcsCounters};
pub use open_loop::OpenLoop;
pub use packet::{Address, Ecn, Packet};
pub use port::{
    Admission, Counters, Link, Loss, MarkAt, Marking, Port, Queue, Speed, Trim, WhileDown, cable,
};
pub use random::Random;
pub use switch::{Multipath, Switch};
pub use tcp::Tcp;

use crate::kernel::{Incoming, Node, Outbox, Time};

#[derive(Clone, Hash)]
pub enum Timer<T> {
    /// the port of this number may transmit its next packet
    TxDone(u32),
    /// of the transport at a host
    Transport(T),
}

/// input event
#[derive(Clone, Hash)]
pub enum Input<S> {
    /// to a host: for its transport
    Start(S),
    /// to an optical circuit switch: connect `port` to `peer`, or to nothing
    Reconfigure { port: u32, peer: Option<u32> },
    /// to a host or a switch: the link at `port` is down until `until`
    LinkDown {
        port: u32,
        until: Time,
        packets: WhileDown,
    },
}

#[derive(Clone, PartialEq, Eq, Debug)]
pub enum Record<R> {
    /// queue full
    Dropped {
        dst: Address,
        src: Address,
        bytes: u32,
    },
    /// lost on a link, or at an optical circuit switch with no lit circuit
    Lost {
        dst: Address,
        src: Address,
        bytes: u32,
    },
    /// queue full: forwarded without its payload
    Trimmed {
        dst: Address,
        src: Address,
    },
    /// a switch had no route
    Unroutable {
        dst: Address,
    },
    Transport(R),
}

/// outbox of a node of a network whose transport has header `H`, timer `T` and record `R`
pub type Out<H, T, R> = Outbox<Packet<H>, Timer<T>, Record<R>>;

#[derive(Clone)]
pub enum Device<T: Transport> {
    Host(Host<T>),
    Switch(Switch<T::Header>),
    Ocs(Ocs),
}

impl<T: Transport> Device<T> {
    pub fn host(&self) -> Option<&Host<T>> {
        match self {
            Device::Host(host) => Some(host),
            _ => None,
        }
    }

    pub fn switch(&self) -> Option<&Switch<T::Header>> {
        match self {
            Device::Switch(switch) => Some(switch),
            _ => None,
        }
    }

    pub fn ocs(&self) -> Option<&Ocs> {
        match self {
            Device::Ocs(ocs) => Some(ocs),
            _ => None,
        }
    }
}

impl<T: Transport> Node for Device<T> {
    type Message = Packet<T::Header>;
    type Timer = Timer<T::Timer>;
    type Input = Input<T::Start>;
    type Record = Record<T::Record>;

    fn message(
        &mut self,
        now: Time,
        from: Incoming,
        packet: Packet<T::Header>,
        out: &mut Out<T::Header, T::Timer, T::Record>,
    ) {
        match self {
            Device::Host(host) => host.receive(now, from.0, packet, out),
            Device::Switch(switch) => switch.forward(now, packet, out),
            Device::Ocs(ocs) => ocs.pass(now, from.0, packet, out),
        }
    }

    fn timer(
        &mut self,
        now: Time,
        timer: Timer<T::Timer>,
        out: &mut Out<T::Header, T::Timer, T::Record>,
    ) {
        match (self, timer) {
            (Device::Host(host), timer) => host.timer(now, timer, out),
            (Device::Switch(switch), Timer::TxDone(port)) => switch.tx_done(now, port, out),
            _ => {}
        }
    }

    fn input(
        &mut self,
        now: Time,
        input: Input<T::Start>,
        out: &mut Out<T::Header, T::Timer, T::Record>,
    ) {
        match (self, input) {
            (Device::Host(host), Input::Start(start)) => host.start(now, start, out),
            (
                Device::Host(host),
                Input::LinkDown {
                    port,
                    until,
                    packets,
                },
            ) => host.link_down(now, port, (until, packets), out),
            (
                Device::Switch(switch),
                Input::LinkDown {
                    port,
                    until,
                    packets,
                },
            ) => switch.link_down(now, port, (until, packets), out),
            (Device::Ocs(ocs), Input::Reconfigure { port, peer }) => {
                ocs.reconfigure(now, port, peer)
            }
            _ => {}
        }
    }
}
