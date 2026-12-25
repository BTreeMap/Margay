//! packet networks on the kernel: frames, ports, switches, hosts, transports

mod burst;
mod fat_tree;
mod frame;
mod host;
mod leaf_spine;
mod ndp;
mod network;
mod ocs;
mod port;
pub mod presets;
mod random;
mod switch;
pub mod tcp;
pub mod workload;

pub use burst::{Burst, Message, Part, Received};
pub use fat_tree::FatTree;
pub use frame::{Address, Ecn, Frame};
pub use host::{Host, Nic, Transport};
pub use leaf_spine::LeafSpine;
pub use ndp::{Config as NdpConfig, Done, Flow, Ndp, Segment};
pub use network::{Built, Network, NetworkError, OcsId, PortOf, SwitchId};
pub use ocs::{Fiber, Ocs, Passed};
pub use port::{Class, Counts, Line, Loss, Mark, Offer, Port, Trim, WhileDown, cable};
pub use random::Random;
pub use switch::{Among, Switch};
pub use tcp::Tcp;

use crate::kernel::{Node, Outbox, Source, Time};

/// every event of a network
#[derive(Clone, Hash)]
pub enum Signal<H, W, S> {
    /// last bit of a frame, off an edge
    Frame(Frame<H>),
    /// timer: the port of this number has sent its frame
    Free(u32),
    /// timer of a transport
    Wake(W),
    /// input to a transport
    Start(S),
    /// input to an optical circuit switch: join `port` to `to`, or to nothing
    Circuit {
        /// number of the port
        port: u32,
        /// its partner from now
        to: Option<u32>,
    },
    /// input to a host or a switch: the link at `port` is down until `until`
    Down {
        /// number of the port. a host has one
        port: u32,
        /// when it may send again
        until: Time,
        /// what it does with the frames it is given meanwhile
        frames: WhileDown,
    },
}

/// entry of the trace of a network
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum Record<R> {
    /// a port had no room: the frame is gone
    Dropped {
        /// where it was going
        to: Address,
        /// where it came from
        from: Address,
        /// its length
        bytes: u32,
    },
    /// the frame was lost on the way: by a line, or at a circuit switch with no lit circuit
    Lost {
        /// where it was going
        to: Address,
        /// where it came from
        from: Address,
        /// its length
        bytes: u32,
    },
    /// a port had no room: the frame goes on without its payload
    Trimmed {
        /// where it is going
        to: Address,
        /// where it came from
        from: Address,
    },
    /// a switch had no route: the frame is gone
    Unroutable {
        /// where it was going
        to: Address,
    },
    /// from a transport
    Transport(R),
}

/// events of a network with transport `T`
pub type SignalOf<T> =
    Signal<<T as Transport>::Header, <T as Transport>::Wake, <T as Transport>::Start>;

/// what handlers of a network with transport `T` write to
pub type OutboxOf<T> = Outbox<SignalOf<T>, Record<<T as Transport>::Record>>;

/// node of a network
#[derive(Clone)]
pub enum Device<T: Transport> {
    /// end of flows
    Host(Host<T>),
    /// forwards frames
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
    type Message = SignalOf<T>;
    type Record = Record<T::Record>;

    fn handle(&mut self, now: Time, from: Source, signal: SignalOf<T>, out: &mut OutboxOf<T>) {
        match self {
            Device::Host(host) => host.handle(now, from, signal, out),
            Device::Switch(switch) => switch.handle(now, signal, out),
            Device::Ocs(ocs) => ocs.handle(now, from, signal, out),
        }
    }
}
