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

use crate::kernel::{Node, Outbox, Source, Time};

#[derive(Clone, Hash)]
pub enum Event<H, T, S> {
    /// off an edge, when the node may act on it
    Packet(Packet<H>),
    /// timer: the port of this number may transmit its next packet
    TxDone(u32),
    Timer(T),
    Start(S),
    /// input to an optical circuit switch: connect `port` to `peer`, or to nothing
    Reconfigure {
        port: u32,
        peer: Option<u32>,
    },
    /// input to a host or a switch: the link at `port` is down until `until`. a host has
    /// port 0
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

pub type EventOf<T> =
    Event<<T as Transport>::Header, <T as Transport>::Timer, <T as Transport>::Start>;

pub type OutboxOf<T> = Outbox<EventOf<T>, Record<<T as Transport>::Record>>;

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
