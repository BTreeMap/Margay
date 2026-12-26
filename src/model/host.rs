//! a host: an application, a transport, and one port on each plane it attaches to

use super::app::{Application, Arrivals, Socket};
use super::directory::{Directory, HostId};
use super::packet::{Address, Frame, Packet};
use super::port::{Admission, Port, WhileDown};
use super::program::{PayloadOf, Program, Signal};
use super::routes::{Far, Onward};
use super::{Fault, Record, Timer, Wire};
use crate::kernel::{Duration, Outbox, Time};
use std::collections::BTreeSet;
use std::convert::Infallible;
use std::hash::Hash;
use std::sync::Arc;

/// bytes for the application at another host
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct Flow {
    pub dst: HostId,
    /// names it at its sender for the whole run, long after it has ended: late packets
    /// still carry the name. a host that starts a second flow with it panics
    pub id: u32,
    /// payload bytes, 1 at least
    pub size: u64,
}

impl Flow {
    /// packets it takes at `mss` payload bytes each
    pub(super) fn packets(&self, mss: u32) -> u32 {
        let packets = self.size.div_ceil(mss.into());
        u32::try_from(packets).unwrap_or_else(|_| {
            let Flow { id, size, .. } = self;
            panic!("flow {id} of {size} bytes takes {packets} packets, and 2^32 - 1 can be counted")
        })
    }
}

/// the protocol at a host. a port is named by its number at the host
pub trait Transport: Sized {
    type Header: Hash + Clone;
    type Timer: Hash + Clone;
    type Record;

    /// the application has `flow` to send
    fn start<N: Nic<Self>>(&mut self, flow: Flow, nic: &mut N);
    /// `packet` came in at `port`
    fn receive<N: Nic<Self>>(&mut self, port: u32, packet: Packet<Self::Header>, nic: &mut N);
    fn timer<N: Nic<Self>>(&mut self, timer: Self::Timer, nic: &mut N);
    /// `port` is idle, after `Nic::notify_idle`
    fn port_idle<N: Nic<Self>>(&mut self, _port: u32, _nic: &mut N) {}
    /// the link of `port` has gone down, or up before its time. one that comes up at the
    /// end of its time says so to a transport that asked for `port_idle`
    fn link_changed<N: Nic<Self>>(&mut self, _port: u32, _nic: &mut N) {}
}

/// a transport that hears `M`, what the program of a switch tells the host at the far end
/// of a port. a transport to which it means nothing writes `impl Hears<M> for T {}`
pub trait Hears<M>: Transport {
    fn message<N: Nic<Self>>(&mut self, _port: u32, _message: M, _nic: &mut N) {}
}

/// where no program tells anyone anything
impl<T: Transport> Hears<Infallible> for T {}

/// what a transport may do during one call. a port number the host does not have panics
pub trait Nic<T: Transport> {
    fn now(&self) -> Time;
    fn host(&self) -> HostId;
    fn ports(&self) -> u32;
    /// where `port` attaches: the source address of what it sends
    fn address(&self, port: u32) -> Address;
    fn directory(&self) -> &Directory;
    fn send(&mut self, port: u32, packet: Packet<T::Header>) -> Admission;
    /// sends the answer to the packet being received: what switches said with that one goes
    /// back with this one. in any other call it is `send`
    fn reply(&mut self, port: u32, packet: Packet<T::Header>) -> Admission;
    /// what switches say with the packet being received: on its own way, or in an answer on
    /// the way of the packet it answers. none if their program does not signal
    fn signal(&self) -> Option<Signal>;
    /// queue length of `port`, in bytes
    fn queue_length(&self, port: u32) -> u64;
    /// the link of `port` is up, for what the host sends
    fn is_up(&self, port: u32) -> bool;
    /// asks for `Transport::port_idle` once `port` has sent everything
    fn notify_idle(&mut self, port: u32);
    fn timer(&mut self, delay: Duration, timer: T::Timer);
    fn record(&mut self, record: impl Fn() -> T::Record);
    /// tells the application that the transport is done with `flow`, which it started
    fn sent(&mut self, flow: Flow);
    /// tells the application that flow `id` from `src` has arrived in full
    fn received(&mut self, src: HostId, id: u32);
}

/// a port of a network whose hosts have the transport `T` and whose switches run `S`
pub(super) type PortIn<T, S> = Port<PayloadOf<<T as Transport>::Header, S>>;

#[derive(Clone)]
pub struct Host<T: Transport, A: Application = Arrivals, S: Program<T::Header> = ()> {
    id: HostId,
    ports: Ports<PayloadOf<T::Header, S>>,
    transport: T,
    app: A,
    flows: Flows,
    directory: Arc<Directory>,
    /// what the transport told the application in the call being handled
    notices: Vec<Notice>,
}

/// the flows the application has started
#[derive(Clone, Default)]
struct Flows {
    /// their ids
    started: BTreeSet<u32>,
    /// how many of them the transport is done with
    sent: usize,
}

#[derive(Clone)]
struct Attached<P> {
    address: Address,
    port: Port<P>,
    far: Far,
    /// the transport asked for `port_idle`
    notify: bool,
}

impl<P> Attached<P> {
    /// the port, and the outbox as it sees it
    #[inline(always)]
    fn parts<'a, O>(&'a mut self, out: &'a mut O) -> (&'a mut Port<P>, Onward<'a, O>) {
        let far = &mut self.far;
        (&mut self.port, Onward { far, out })
    }
}

/// one port is held in the host itself: most hosts have one, and a pointer to follow is
/// a cache miss
#[derive(Clone)]
enum Ports<P> {
    One(Attached<P>),
    Many(Box<[Attached<P>]>),
}

impl<P> Ports<P> {
    fn all(&self) -> &[Attached<P>] {
        match self {
            Ports::One(port) => std::slice::from_ref(port),
            Ports::Many(ports) => ports,
        }
    }

    fn all_mut(&mut self) -> &mut [Attached<P>] {
        match self {
            Ports::One(port) => std::slice::from_mut(port),
            Ports::Many(ports) => ports,
        }
    }
}

#[derive(Clone, Copy)]
enum Notice {
    Sent(Flow),
    Received(HostId, u32),
}

type OutOf<T, A, S> = Outbox<
    Frame<PayloadOf<<T as Transport>::Header, S>>,
    Timer<
        <T as Transport>::Timer,
        <A as Application>::Timer,
        <S as Program<<T as Transport>::Header>>::Timer,
    >,
    Record<
        <T as Transport>::Record,
        <A as Application>::Record,
        <S as Program<<T as Transport>::Header>>::Record,
    >,
>;

/// the host below its transport, for one call
struct Below<'a, T: Transport, A: Application, S: Program<T::Header>> {
    now: Time,
    id: HostId,
    ports: &'a mut [Attached<PayloadOf<T::Header, S>>],
    directory: &'a Directory,
    /// of the packet being received
    shim: S::Shim,
    notices: &'a mut Vec<Notice>,
    /// `notices` got one in this call. kept here so that a call without one reads
    /// nothing more of the host
    told: bool,
    out: &'a mut OutOf<T, A, S>,
}

/// the host below its application, for one call
struct Calls<'a, T: Transport, A: Application, S: Program<T::Header>> {
    transport: &'a mut T,
    flows: &'a mut Flows,
    below: Below<'a, T, A, S>,
}

impl<T: Transport, A: Application, S: Program<T::Header>> Host<T, A, S> {
    /// each port with the address it attaches at and what is there. port `n` sends on
    /// outgoing edge `n` and hears incoming edge `n`
    pub(super) fn new(
        id: HostId,
        ports: Vec<(Address, PortIn<T, S>, Far)>,
        (transport, app): (T, A),
        directory: Arc<Directory>,
    ) -> Host<T, A, S> {
        let numbered = Port::are_numbered(ports.iter().map(|(_, port, _)| port));
        assert!(numbered, "port n of a host has number n");
        let attached = |(address, port, far)| Attached {
            address,
            port,
            far,
            notify: false,
        };
        let mut ports: Vec<_> = ports.into_iter().map(attached).collect();
        let ports = match ports.len() {
            1 => Ports::One(ports.remove(0)),
            _ => Ports::Many(ports.into()),
        };
        Host {
            id,
            ports,
            transport,
            app,
            flows: Flows::default(),
            directory,
            notices: Vec::new(),
        }
    }

    pub fn transport(&self) -> &T {
        &self.transport
    }

    pub fn app(&self) -> &A {
        &self.app
    }

    /// flows the application has started and the transport is not done with. what is left
    /// when a run has no more events never ends: its packets were lost and nothing sends
    /// them again
    pub fn unfinished(&self) -> usize {
        self.flows.started.len() - self.flows.sent
    }

    /// panics if the host has no such port
    pub fn port(&self, port: u32) -> &Port<PayloadOf<T::Header, S>> {
        &self.ports.all()[port as usize].port
    }

    pub fn ports(&self) -> impl Iterator<Item = &Port<PayloadOf<T::Header, S>>> {
        self.ports.all().iter().map(|at| &at.port)
    }

    fn parts<'a>(
        &'a mut self,
        now: Time,
        out: &'a mut OutOf<T, A, S>,
    ) -> (&'a mut A, Calls<'a, T, A, S>) {
        let below = Below {
            now,
            id: self.id,
            ports: self.ports.all_mut(),
            directory: &self.directory,
            shim: S::Shim::default(),
            notices: &mut self.notices,
            told: false,
            out,
        };
        let calls = Calls {
            transport: &mut self.transport,
            flows: &mut self.flows,
            below,
        };
        (&mut self.app, calls)
    }

    /// tells the application what the transport reported, and what that led to in turn
    fn settle(&mut self, now: Time, out: &mut OutOf<T, A, S>) {
        let mut next = 0;
        while let Some(notice) = self.notices.get(next).copied() {
            next += 1;
            let (app, mut calls) = self.parts(now, out);
            match notice {
                Notice::Sent(flow) => {
                    calls.flows.sent += 1;
                    app.sent(flow, &mut calls);
                }
                Notice::Received(src, id) => app.received(src, id, &mut calls),
            }
        }
        self.notices.clear();
    }

    pub(super) fn receive(
        &mut self,
        now: Time,
        port: u32,
        frame: Frame<PayloadOf<T::Header, S>>,
        out: &mut OutOf<T, A, S>,
    ) where
        T: Hears<S::Message>,
    {
        let packet = match frame {
            Frame::Packet(packet) => packet,
            Frame::Pause { class, paused } => {
                let at = &mut self.ports.all_mut()[port as usize];
                let notify = at.notify;
                let (port, mut wire) = at.parts(out);
                port.pause(now, class, paused, &mut wire);
                if notify {
                    port.arm(now, &mut wire);
                }
                return;
            }
            // no host has a fiber to an optical circuit switch
            Frame::Dark { .. } | Frame::Connect(_) => return,
        };
        let dst = packet.dst;
        let (_, mut calls) = self.parts(now, out);
        match packet.open() {
            Err(message) => calls.transport.message(port, message, &mut calls.below),
            Ok(_) if calls.below.ports[port as usize].address != dst => {
                return calls.below.out.fault(|| Fault::Unroutable { dst });
            }
            Ok((packet, shim)) => {
                calls.below.shim = shim;
                calls.transport.receive(port, packet, &mut calls.below);
            }
        }
        if calls.below.told {
            self.settle(now, out);
        }
    }

    pub(super) fn timer(
        &mut self,
        now: Time,
        timer: Timer<T::Timer, A::Timer, S::Timer>,
        out: &mut OutOf<T, A, S>,
    ) {
        let (app, mut calls) = self.parts(now, out);
        match timer {
            Timer::Transport(timer) => calls.transport.timer(timer, &mut calls.below),
            Timer::App(timer) => app.timer(timer, &mut calls),
            Timer::Program(_) | Timer::Rotate => {}
            Timer::TxDone(port) => {
                let (at, mut wire) = calls.below.ports[port as usize].parts(calls.below.out);
                let freed = at.tx_done(now, &mut wire);
                calls.below.freed(port, freed, calls.transport);
            }
        }
        if calls.below.told {
            self.settle(now, out);
        }
    }

    pub(super) fn input(&mut self, now: Time, input: A::Input, out: &mut OutOf<T, A, S>) {
        let (app, mut calls) = self.parts(now, out);
        app.input(input, &mut calls);
        if calls.below.told {
            self.settle(now, out);
        }
    }

    pub(super) fn link_down(
        &mut self,
        now: Time,
        port: u32,
        down: (Time, WhileDown),
        out: &mut OutOf<T, A, S>,
    ) {
        let (_, mut calls) = self.parts(now, out);
        let Some(at) = calls.below.ports.get_mut(port as usize) else {
            return;
        };
        let (at, mut wire) = at.parts(calls.below.out);
        let freed = at.link_down(now, down, &mut wire);
        calls.below.freed(port, freed, calls.transport);
        calls.transport.link_changed(port, &mut calls.below);
        if calls.below.told {
            self.settle(now, out);
        }
    }
}

impl<T: Transport, A: Application, S: Program<T::Header>> Below<'_, T, A, S> {
    fn freed(&mut self, port: u32, freed: bool, transport: &mut T) {
        let at = &mut self.ports[port as usize];
        if freed && at.notify && at.port.queue_length() == 0 {
            at.notify = false;
            transport.port_idle(port, self);
        }
    }
}

impl<T: Transport, A: Application, S: Program<T::Header>> Nic<T> for Below<'_, T, A, S> {
    fn now(&self) -> Time {
        self.now
    }

    fn host(&self) -> HostId {
        self.id
    }

    fn ports(&self) -> u32 {
        self.ports.len() as u32
    }

    fn address(&self, port: u32) -> Address {
        self.ports[port as usize].address
    }

    fn directory(&self) -> &Directory {
        self.directory
    }

    #[inline(always)]
    fn send(&mut self, port: u32, packet: Packet<T::Header>) -> Admission {
        let (port, mut wire) = self.ports[port as usize].parts(self.out);
        port.enqueue(self.now, packet.seal(S::Shim::default()), &mut wire)
    }

    #[inline(always)]
    fn reply(&mut self, port: u32, packet: Packet<T::Header>) -> Admission {
        let packet = packet.seal(S::reflect(&self.shim));
        let (port, mut wire) = self.ports[port as usize].parts(self.out);
        port.enqueue(self.now, packet, &mut wire)
    }

    #[inline(always)]
    fn signal(&self) -> Option<Signal> {
        S::signal(&self.shim)
    }

    fn queue_length(&self, port: u32) -> u64 {
        self.ports[port as usize].port.queue_length()
    }

    fn is_up(&self, port: u32) -> bool {
        self.ports[port as usize].port.is_up(self.now)
    }

    fn notify_idle(&mut self, port: u32) {
        let at = &mut self.ports[port as usize];
        at.notify = true;
        let (port, mut wire) = at.parts(self.out);
        port.arm(self.now, &mut wire);
    }

    fn timer(&mut self, delay: Duration, timer: T::Timer) {
        self.out.timer(delay, Timer::Transport(timer));
    }

    fn record(&mut self, record: impl Fn() -> T::Record) {
        self.out.record(|| Record::Transport(record()));
    }

    fn sent(&mut self, flow: Flow) {
        self.notices.push(Notice::Sent(flow));
        self.told = true;
    }

    fn received(&mut self, src: HostId, id: u32) {
        self.notices.push(Notice::Received(src, id));
        self.told = true;
    }
}

impl<T: Transport, A: Application, S: Program<T::Header>> Socket<A> for Calls<'_, T, A, S> {
    fn now(&self) -> Time {
        self.below.now
    }

    fn host(&self) -> HostId {
        self.below.id
    }

    fn start(&mut self, flow: Flow) {
        let (host, id) = (self.below.id.0, flow.id);
        assert!(
            flow.size > 0,
            "host {host} starts flow {id}, which has no bytes"
        );
        assert!(
            self.flows.started.insert(id),
            "host {host} starts a second flow {id}"
        );
        self.transport.start(flow, &mut self.below);
    }

    fn timer(&mut self, delay: Duration, timer: A::Timer) {
        self.below.out.timer(delay, Timer::App(timer));
    }

    fn record(&mut self, record: impl Fn() -> A::Record) {
        self.below.out.record(|| Record::App(record()));
    }
}
