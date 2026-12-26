//! packet networks on the kernel: packets, ports, switches, hosts, transports, applications

pub mod app;
mod directory;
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
pub mod uet;
pub mod workload;

pub use app::{Application, Arrivals, Socket};
pub use directory::{Directory, HostId};
pub use fat_tree::FatTree;
pub use host::{Flow, Host, Nic, Transport};
pub use leaf_spine::LeafSpine;
pub use ndp::Ndp;
pub use network::{Built, Network, NetworkError, OcsId, PortOf, SwitchId};
pub use ocs::{Fiber, Ocs, OcsCounters};
pub use open_loop::OpenLoop;
pub use packet::{Address, Ecn, Packet, Trimming};
pub use port::{
    Admission, Counters, Link, Loss, MarkAt, Marking, Port, Queue, Speed, Trim, WhileDown, cable,
};
pub use random::Random;
pub use switch::{Multipath, NextHops, Switch};
pub use tcp::Tcp;
pub use uet::Uet;

use crate::kernel::{Duration, Incoming, Node, Outbox, OutboxOf, Outgoing, Time};
use std::convert::Infallible;

/// `T` and `A`: the timers of the transport and of the application at a host
#[derive(Clone, Hash)]
pub enum Timer<T, A = Infallible> {
    /// the port of this number may transmit its next packet
    TxDone(u32),
    Transport(T),
    App(A),
}

/// input event
#[derive(Clone, Hash)]
pub enum Input<A> {
    /// to a host: for its application
    App(A),
    /// to an optical circuit switch: connect `port` to `peer`, or to nothing
    Reconfigure { port: u32, peer: Option<u32> },
    /// to a host or a switch: the link at `port` is down until `until`
    LinkDown {
        port: u32,
        until: Time,
        packets: WhileDown,
    },
}

/// a packet that did not get through whole
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Fault {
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
    Trimmed { dst: Address, src: Address },
    /// a switch had no route, or a host got a packet for another address
    Unroutable { dst: Address },
}

/// `R` and `A`: the records of the transport and of the application at a host
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum Record<R, A = Infallible> {
    Fault(Fault),
    Transport(R),
    App(A),
}

/// what a port needs of the node it is part of
pub trait Wire<H> {
    fn send(&mut self, edge: Outgoing, delay: Duration, packet: Packet<H>);
    /// asks for `Timer::TxDone` of `port`
    fn tx_done(&mut self, delay: Duration, port: u32);
    fn fault(&mut self, fault: impl Fn() -> Fault);
}

impl<H, T, A, R, B> Wire<H> for Outbox<Packet<H>, Timer<T, A>, Record<R, B>> {
    #[inline(always)]
    fn send(&mut self, edge: Outgoing, delay: Duration, packet: Packet<H>) {
        Outbox::send(self, edge, delay, packet);
    }

    #[inline]
    fn tx_done(&mut self, delay: Duration, port: u32) {
        self.timer(delay, Timer::TxDone(port));
    }

    #[inline]
    fn fault(&mut self, fault: impl Fn() -> Fault) {
        self.record(|| Record::Fault(fault()));
    }
}

#[derive(Clone)]
pub enum Device<T: Transport, A: Application = Arrivals> {
    Host(Host<T, A>),
    Switch(Switch<T::Header>),
    Ocs(Ocs),
}

impl<T: Transport, A: Application> Device<T, A> {
    pub fn host(&self) -> Option<&Host<T, A>> {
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

impl<T: Transport, A: Application> Node for Device<T, A> {
    type Message = Packet<T::Header>;
    type Timer = Timer<T::Timer, A::Timer>;
    type Input = Input<A::Input>;
    type Record = Record<T::Record, A::Record>;

    fn message(
        &mut self,
        now: Time,
        from: Incoming,
        packet: Packet<T::Header>,
        out: &mut OutboxOf<Self>,
    ) {
        match self {
            Device::Host(host) => host.receive(now, from.0, packet, out),
            Device::Switch(switch) => switch.forward(now, packet, out),
            Device::Ocs(ocs) => ocs.pass(now, from.0, packet, out),
        }
    }

    fn timer(&mut self, now: Time, timer: Self::Timer, out: &mut OutboxOf<Self>) {
        match (self, timer) {
            (Device::Host(host), timer) => host.timer(now, timer, out),
            (Device::Switch(switch), Timer::TxDone(port)) => switch.tx_done(now, port, out),
            _ => {}
        }
    }

    fn input(&mut self, now: Time, input: Self::Input, out: &mut OutboxOf<Self>) {
        match (self, input) {
            (Device::Host(host), Input::App(input)) => host.input(now, input, out),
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
