//! packet networks on the kernel: packets, ports, switches, hosts, transports

mod burst;
mod fat_tree;
mod host;
mod leaf_spine;
mod ndp;
mod network;
mod ocs;
mod packet;
mod port;
pub mod presets;
mod random;
mod switch;
pub mod tcp;
pub mod workload;

pub use burst::{Burst, Message, Part, Received};
pub use fat_tree::FatTree;
pub use host::{Host, Nic, Transport};
pub use leaf_spine::LeafSpine;
pub use ndp::{Config as NdpConfig, Done, Flow, Ndp, Segment};
pub use network::{Built, Network, NetworkError, OcsId, PortOf, SwitchId};
pub use ocs::{Fiber, Ocs, Passed};
pub use packet::{Address, Ecn, Packet};
pub use port::{
    Admission, Counters, Link, Loss, MarkAt, Marking, Port, Queue, Speed, Trim, WhileDown, cable,
};
pub use random::Random;
pub use switch::{Multipath, Switch};
pub use tcp::Tcp;

use crate::kernel::{Node, Outbox, Source, Time};

#[derive(Clone, Hash)]
pub enum Event<H, T, S> {
    /// off an edge, when the node may act on it
    Packet(Packet<H>),
    /// timer: the port of this number may send its next packet
    TxDone(u32),
    /// timer of a transport
    Timer(T),
    /// input to a transport
    Start(S),
    /// input to an optical circuit switch: connect `port` to `peer`, or to nothing
    Reconfigure { port: u32, peer: Option<u32> },
    /// input to a host or a switch: the link at `port` is down until `until`. a host has
    /// port 0
    LinkDown {
        port: u32,
        until: Time,
        packets: WhileDown,
    },
}

/// entry of the trace of a network
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum Record<R> {
    /// a port had no room: the packet is gone
    Dropped {
        /// where it was going
        dst: Address,
        /// where it came from
        src: Address,
        /// its length
        bytes: u32,
    },
    /// the packet was lost on the way: by a line, or at a circuit switch with no lit circuit
    Lost {
        /// where it was going
        dst: Address,
        /// where it came from
        src: Address,
        /// its length
        bytes: u32,
    },
    /// a port had no room: the packet goes on without its payload
    Trimmed {
        /// where it is going
        dst: Address,
        /// where it came from
        src: Address,
    },
    /// a switch had no route: the packet is gone
    Unroutable {
        /// where it was going
        dst: Address,
    },
    /// from a transport
    Transport(R),
}

/// events of a network with transport `T`
pub type EventOf<T> =
    Event<<T as Transport>::Header, <T as Transport>::Timer, <T as Transport>::Start>;

/// what handlers of a network with transport `T` write to
pub type OutboxOf<T> = Outbox<EventOf<T>, Record<<T as Transport>::Record>>;

/// node of a network
#[derive(Clone)]
pub enum Device<T: Transport> {
    /// end of flows
    Host(Host<T>),
    /// forwards packets
    Switch(Switch<T::Header>),
    /// steers light
    Ocs(Ocs),
}

impl<T: Transport> Device<T> {
    /// the host, if it is one
    pub fn host(&self) -> Option<&Host<T>> {
        match self {
            Device::Host(host) => Some(host),
            _ => None,
        }
    }

    /// the switch, if it is one
    pub fn switch(&self) -> Option<&Switch<T::Header>> {
        match self {
            Device::Switch(switch) => Some(switch),
            _ => None,
        }
    }

    /// the optical circuit switch, if it is one
    pub fn ocs(&self) -> Option<&Ocs> {
        match self {
            Device::Ocs(ocs) => Some(ocs),
            _ => None,
        }
    }
}

impl<T: Transport> Node for Device<T> {
    type Message = EventOf<T>;
    type Record = Record<T::Record>;

    fn handle(&mut self, now: Time, from: Source, event: EventOf<T>, out: &mut OutboxOf<T>) {
        match self {
            Device::Host(host) => host.handle(now, from, event, out),
            Device::Switch(switch) => switch.handle(now, event, out),
            Device::Ocs(ocs) => ocs.handle(now, from, event, out),
        }
    }
}
