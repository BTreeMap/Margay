//! packet networks on the kernel: packets, ports, switches, hosts, transports, applications

pub mod app;
mod both;
mod buffer;
mod cbfc;
pub mod dcpim;
mod directory;
pub mod expresspass;
pub mod fastpass;
mod fat_tree;
mod format;
pub mod homa;
mod host;
mod leaf_spine;
pub mod ndp;
mod network;
mod ocs;
pub mod open_loop;
mod packet;
pub mod phost;
mod port;
pub mod presets;
pub mod program;
mod psn;
mod random;
mod rate;
pub mod roce;
pub mod rotor_lb;
mod routes;
mod scheduler;
mod switch;
mod switch_port;
pub mod tcp;
mod topology;
mod turns;
pub mod uet;
pub mod workload;

pub use app::{Application, Host, RingAllReduce};
pub use both::{Both, Either};
pub use buffer::{Alpha, Buffer, Pfc, Xoff};
pub use cbfc::{Cbfc, CreditCounts, CreditLimit, CreditUpdate};
pub use dcpim::Dcpim;
pub use directory::{Directory, HostId};
pub use expresspass::ExpressPass;
pub use fastpass::Fastpass;
pub use fat_tree::FatTree;
pub use format::FormatError;
pub use homa::Homa;
pub use host::{Flow, HostNode, MessageHandler, Nic, Transport};
pub use leaf_spine::LeafSpine;
pub use ndp::Ndp;
pub use network::{Network, NetworkError, NetworkInputs, NodeMap, OcsId, PortId, SwitchId};
pub use ocs::{Circuit, CircuitSchedule, Fiber, Ocs, OcsCounters, RotorSchedule};
pub use open_loop::OpenLoop;
pub use packet::{Address, Ecn, Frame, Headers, Packet, Trim};
pub use phost::Phost;
pub use port::{
    Admission, Link, LossModel, MarkAt, Marking, Outage, Port, PortCounters, Queue,
    QueueDiscipline, RoundRobin, Speed, Trimming, WhileDown, cable,
};
pub use program::{Asic, Hop, Program, Signal};
pub use random::Random;
pub use rate::Rate;
pub use roce::Roce;
pub use rotor_lb::RotorLb;
pub use routes::Multipath;
pub use scheduler::Shaper;
pub use switch::Switch;
pub use switch_port::SwitchPort;
pub use tcp::{Mptcp, Tcp};
pub use topology::{Cable, Path, Topology};
pub use uet::Uet;

use crate::kernel::{Duration, InEdge, Node, OutEdge, Outbox, OutboxOf, Time};
use program::HeadersOf;
use std::convert::Infallible;

/// `T` and `A`: the timers of the transport and of the application at a host. `S`: of the
/// program at a switch
#[derive(Clone, Hash)]
#[non_exhaustive]
pub enum Timer<T, A = Infallible, S = Infallible> {
    /// the port of this number may transmit its next packet
    TxDone(u32),
    Transport(T),
    App(A),
    Program(S),
    /// an optical circuit switch goes on to its next matching
    Rotate,
    /// the port of this number may send its next credit update
    Credits(u32, CreditUpdate),
}

/// where a packet came in that a program made or held back
const NO_PORT: u32 = u32::MAX;

/// input event
#[derive(Clone, Hash)]
#[non_exhaustive]
pub enum Input<A, S = Infallible> {
    /// to a host: for its application
    App(A),
    /// to a switch: for its program
    Program(S),
    /// to an optical circuit switch: connect `port` to `peer`, or to nothing
    Reconfigure { port: u32, peer: Option<u32> },
    /// to an optical circuit switch: go on to the next matching now, and after every slot
    Rotate,
    /// the link at `port`. an optical circuit switch sees `Outage::CableCut` alone
    LinkDown { port: u32, outage: Outage },
}

/// a packet that did not get through whole
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
#[non_exhaustive]
pub enum Loss {
    /// queue full
    Dropped {
        dst: Address,
        src: Address,
        bytes: u32,
    },
    /// queue full: forwarded without its payload
    Trimmed { dst: Address, src: Address },
    /// on a link, as its `LossModel` says
    Corrupted {
        dst: Address,
        src: Address,
        bytes: u32,
    },
    /// at an optical circuit switch, with no circuit or before it is lit
    NoCircuit {
        dst: Address,
        src: Address,
        bytes: u32,
    },
    /// a switch had no route, or a host got a packet for another address
    Unroutable { dst: Address },
}

/// `R` and `A`: the records of the transport and of the application at a host. `S`: of the
/// program at a switch
#[derive(Clone, PartialEq, Eq, Debug)]
#[non_exhaustive]
pub enum Record<R, A = Infallible, S = Infallible> {
    Loss(Loss),
    Transport(R),
    App(A),
    Program(S),
}

/// what a port may do during one call. `P`: what a packet carries
pub trait Wire<P> {
    fn send(&mut self, edge: OutEdge, delay: Duration, frame: Frame<P>);
    /// asks for `Timer::TxDone` of `port`
    fn tx_done(&mut self, delay: Duration, port: u32);
    /// asks for `Timer::Credits` of `port`
    fn credit_update(&mut self, delay: Duration, port: u32, update: CreditUpdate);
    /// for the records of the run
    fn lost(&mut self, loss: impl Fn() -> Loss);
    /// `packet` goes on the wire, as soon as this returns
    #[inline(always)]
    fn departs(&mut self, _hop: impl FnOnce(&Packet<P>) -> Hop, _packet: &mut Packet<P>) {}
}

impl<P, T, A, S, R, B, Q> Wire<P> for Outbox<Frame<P>, Timer<T, A, S>, Record<R, B, Q>> {
    #[inline(always)]
    fn send(&mut self, edge: OutEdge, delay: Duration, frame: Frame<P>) {
        Outbox::send(self, edge, delay, frame);
    }

    #[inline]
    fn tx_done(&mut self, delay: Duration, port: u32) {
        self.timer(delay, Timer::TxDone(port));
    }

    fn credit_update(&mut self, delay: Duration, port: u32, update: CreditUpdate) {
        self.timer(delay, Timer::Credits(port, update));
    }

    #[inline]
    fn lost(&mut self, loss: impl Fn() -> Loss) {
        self.record(|| Record::Loss(loss()));
    }
}

impl<H, S: Program<H>, T, A, R, B> switch::Out<H, S>
    for Outbox<Frame<HeadersOf<H, S>>, Timer<T, A, S::Timer>, Record<R, B, S::Record>>
{
    fn program_timer(&mut self, delay: Duration, timer: S::Timer) {
        self.timer(delay, Timer::Program(timer));
    }

    fn program_record(&mut self, record: impl Fn() -> S::Record) {
        self.record(|| Record::Program(record()));
    }
}

/// a node of a network whose hosts have the transport `T` and the application `A`, and whose
/// switches run `S`
#[derive(Clone)]
#[non_exhaustive]
pub enum Device<T: Transport, A: Application = (), S: Program<T::Header> = ()> {
    /// in a box: it is the largest, and most nodes are ports
    Host(Box<HostNode<T, A, S>>),
    Switch(Switch<T::Header, S>),
    SwitchPort(SwitchPort<T::Header, S>),
    Ocs(Ocs),
}

impl<T: Transport, A: Application, S: Program<T::Header>> Device<T, A, S> {
    pub fn host(&self) -> Option<&HostNode<T, A, S>> {
        match self {
            Device::Host(host) => Some(host),
            _ => None,
        }
    }

    pub fn switch(&self) -> Option<&Switch<T::Header, S>> {
        match self {
            Device::Switch(switch) => Some(switch),
            _ => None,
        }
    }

    /// port `number` of the host or the switch. panics if this node does not have it
    pub fn port(&self, number: u32) -> &Port<HeadersOf<T::Header, S>> {
        let first = self.switch_port().map_or(0, SwitchPort::number);
        let at = number.checked_sub(first).and_then(|at| self.nth(at));
        at.expect("a port of this node")
    }

    /// the ports this node has
    pub fn ports(&self) -> impl Iterator<Item = &Port<HeadersOf<T::Header, S>>> {
        (0..).map_while(|at| self.nth(at))
    }

    fn nth(&self, at: u32) -> Option<&Port<HeadersOf<T::Header, S>>> {
        match self {
            Device::Host(host) => host.ports().nth(at as usize),
            Device::Switch(switch) => switch.ports().get(at as usize),
            Device::SwitchPort(one) => (at == 0).then_some(one.port()),
            Device::Ocs(_) => None,
        }
    }

    pub fn switch_port(&self) -> Option<&SwitchPort<T::Header, S>> {
        match self {
            Device::SwitchPort(port) => Some(port),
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

impl<T: Transport, A: Application, S: Program<T::Header>> Node for Device<T, A, S>
where
    T: MessageHandler<<S as Program<<T as Transport>::Header>>::Message>,
{
    type Message = Frame<HeadersOf<T::Header, S>>;
    type Timer = Timer<T::Timer, A::Timer, S::Timer>;
    type Input = Input<A::Input, S::Input>;
    type Record = Record<T::Record, A::Record, S::Record>;

    fn message(&mut self, now: Time, from: InEdge, frame: Self::Message, out: &mut OutboxOf<Self>) {
        match self {
            Device::Host(host) => host.receive(now, from.0, frame, out),
            Device::SwitchPort(port) => port.receive(now, frame, out),
            Device::Switch(switch) => switch.receive(now, from.0, frame, out),
            Device::Ocs(ocs) => ocs.pass(now, from.0, frame, out),
        }
    }

    fn timer(&mut self, now: Time, timer: Self::Timer, out: &mut OutboxOf<Self>) {
        match (self, timer) {
            (Device::Host(host), timer) => host.timer(now, timer, out),
            (Device::SwitchPort(port), Timer::TxDone(_)) => port.tx_done(now, out),
            (Device::Switch(switch), Timer::TxDone(port)) => switch.tx_done(now, port, out),
            (Device::Switch(switch), Timer::Program(timer)) => switch.timer(now, timer, out),
            (Device::Switch(switch), Timer::Credits(port, update)) => {
                switch.credit_update(now, port, update, out);
            }
            (Device::Ocs(ocs), Timer::Rotate) => {
                if let Some(slot) = ocs.rotate(now, out) {
                    out.timer(slot, Timer::Rotate);
                }
            }
            _ => {}
        }
    }

    fn input(&mut self, now: Time, input: Self::Input, out: &mut OutboxOf<Self>) {
        match (self, input) {
            (Device::Host(host), Input::App(input)) => host.input(now, input, out),
            (Device::Switch(switch), Input::Program(input)) => switch.input(now, input, out),
            (Device::Host(host), Input::LinkDown { port, outage }) => {
                host.link_down(now, port, outage, out);
            }
            (Device::Switch(switch), Input::LinkDown { port, outage }) => {
                switch.link_down(now, port, outage, out);
            }
            (Device::SwitchPort(port), Input::LinkDown { outage, .. }) => {
                port.link_down(now, outage, out);
            }
            (
                Device::Ocs(ocs),
                Input::LinkDown {
                    port,
                    outage: Outage::CableCut { until },
                },
            ) => ocs.fiber_cut(now, port, until, out),
            (Device::Ocs(ocs), Input::Reconfigure { port, peer }) => {
                ocs.reconfigure(now, [(port, peer)], out);
            }
            (Device::Ocs(ocs), Input::Rotate) => {
                if let Some(slot) = ocs.rotate(now, out) {
                    out.timer(slot, Timer::Rotate);
                }
            }
            _ => {}
        }
    }
}
