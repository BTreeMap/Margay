//! a host: an application, a transport, and one port on each plane it attaches to

use super::app::{Application, Host};
use super::cbfc::{CreditCounts, CreditUpdate, Credits};
use super::directory::{Directory, HostId};
use super::packet::{Address, Frame, Packet};
use super::port::{Admission, Outage, Port};
use super::program::{HeadersOf, Program, Signal};
use super::routes::{Far, Onward};
use super::{Loss, Record, Timer, Wire};
use crate::kernel::{Duration, Outbox, Time};
use std::convert::Infallible;
use std::hash::Hash;
use std::sync::Arc;

/// bytes for the application at another host
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct Flow {
    pub dst: HostId,
    /// names it at its sender for the whole run, long after it has ended: late packets
    /// still carry the name. each flow a host starts has a higher id than the one before,
    /// or the host panics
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

    /// packets between two hosts have to take the same links in both directions, if they have
    /// the same entropy value. a network where they do not is not built
    const SYMMETRIC_ROUTING: bool = false;

    /// the application has `flow` to send
    fn start<N: Nic<Self>>(&mut self, flow: Flow, nic: &mut N);
    /// `packet` came in at `port`
    fn receive<N: Nic<Self>>(&mut self, port: u32, packet: Packet<Self::Header>, nic: &mut N);
    fn timer<N: Nic<Self>>(&mut self, timer: Self::Timer, nic: &mut N);
    /// `port` is idle, after `Nic::notify_idle`, or has sent a packet, after `Nic::notify_sent`
    fn port_idle<N: Nic<Self>>(&mut self, _port: u32, _nic: &mut N) {}
    /// the far end of `port` has paused `class`, or lets it go on
    fn pause_changed<N: Nic<Self>>(&mut self, _port: u32, _class: u8, _nic: &mut N) {}
    /// the link of `port` has gone down, or up before its time. one that comes up at the
    /// end of its time says so to a transport that asked for `port_idle`
    fn link_changed<N: Nic<Self>>(&mut self, _port: u32, _nic: &mut N) {}
}

/// a transport that handles `M`, the messages of the switches' program to the host at the far
/// end of a port. one that ignores them writes `impl MessageHandler<M> for T {}`
pub trait MessageHandler<M>: Transport {
    fn message<N: Nic<Self>>(&mut self, _port: u32, _message: M, _nic: &mut N) {}
}

/// programs without messages
impl<T: Transport> MessageHandler<Infallible> for T {}

/// what a transport may do during one call. a port number the host does not have panics
pub trait Nic<T: Transport> {
    fn now(&self) -> Time;
    fn host(&self) -> HostId;
    fn ports(&self) -> u32;
    /// where `port` attaches: the source address of what it sends
    fn address(&self, port: u32) -> Address;
    fn directory(&self) -> &Directory;
    fn send(&mut self, port: u32, packet: Packet<T::Header>) -> Admission;
    /// sends the answer to the packet being received, which reflects that packet's signal. in
    /// any other call it is `send`
    fn reply(&mut self, port: u32, packet: Packet<T::Header>) -> Admission;
    /// of the packet being received: from its own path, or reflected in an answer, from the
    /// path of the packet it answers. none if the switches' program has none
    fn signal(&self) -> Option<Signal>;
    /// queue length of `port`, in bytes
    fn queue_length(&self, port: u32) -> u64;
    /// of one traffic class
    fn class_queue_length(&self, port: u32, class: u8) -> u64;
    /// the link of `port` is up, for what the host sends
    fn is_up(&self, port: u32) -> bool;
    /// the far end of `port` has paused `class`, or has no credits for it
    fn is_paused(&self, port: u32, class: u8) -> bool;
    /// a packet would go on the wire of `port` at once
    fn is_idle(&self, port: u32) -> bool;
    /// asks for `Transport::port_idle` once `port` has sent everything. nothing comes of it if
    /// it has already
    fn notify_idle(&mut self, port: u32);
    /// asks for `Transport::port_idle` once the packet on the wire of `port` has left, whatever
    /// is queued. nothing comes of it if there is none
    fn notify_sent(&mut self, port: u32);
    fn timer(&mut self, delay: Duration, timer: T::Timer);
    fn record(&mut self, record: impl Fn() -> T::Record);
    /// tells the application that the transport is done with `flow`, which it started
    fn sent(&mut self, flow: Flow);
    /// tells the application that flow `id` from `src` has arrived in full
    fn received(&mut self, src: HostId, id: u32);
}

/// a port of a network whose hosts have the transport `T` and whose switches run `S`
pub(super) type PortIn<T, S> = Port<HeadersOf<<T as Transport>::Header, S>>;

#[derive(Clone)]
pub struct HostNode<T: Transport, A: Application = (), S: Program<T::Header> = ()> {
    id: HostId,
    ports: Ports<HeadersOf<T::Header, S>>,
    credits: Option<Box<Credits>>,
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
    /// the id of the latest
    last: Option<u32>,
    started: usize,
    /// how many of them the transport is done with
    sent: usize,
}

#[derive(Clone)]
struct Attached<P> {
    address: Address,
    port: Port<P>,
    far: Far,
    /// when the transport wants `port_idle`
    notify: Notify,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Notify {
    Never,
    /// once the packet on the wire has left
    Sent,
    /// once everything has
    Idle,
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
#[allow(clippy::large_enum_variant)]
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
    Frame<HeadersOf<<T as Transport>::Header, S>>,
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
    ports: &'a mut [Attached<HeadersOf<T::Header, S>>],
    credits: Option<&'a mut Credits>,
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

impl<T: Transport, A: Application, S: Program<T::Header>> HostNode<T, A, S> {
    /// each port with the address it attaches at and what is there. port `n` sends on
    /// outgoing edge `n` and hears incoming edge `n`
    pub(super) fn new(
        id: HostId,
        ports: Vec<(Address, PortIn<T, S>, Far)>,
        credits: Option<Box<Credits>>,
        (transport, app): (T, A),
        directory: Arc<Directory>,
    ) -> HostNode<T, A, S> {
        let numbered = Port::are_numbered(ports.iter().map(|(_, port, _)| port));
        assert!(numbered, "port n of a host has number n");
        let attached = |(address, port, far)| Attached {
            address,
            port,
            far,
            notify: Notify::Never,
        };
        let mut ports: Vec<_> = ports.into_iter().map(attached).collect();
        let ports = match ports.len() {
            1 => Ports::One(ports.remove(0)),
            _ => Ports::Many(ports.into()),
        };
        HostNode {
            id,
            ports,
            credits,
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

    /// as `Switch::credits_used`
    pub fn credits_used(&self, port: u32, class: u8) -> Option<u32> {
        self.credits.as_ref()?.used(port, class)
    }

    /// flows the application has started and the transport is not done with. what is left
    /// when a run has no more events never ends: its packets were lost and nothing sends
    /// them again
    pub fn unfinished_flows(&self) -> usize {
        self.flows.started - self.flows.sent
    }

    /// panics if the host has no such port
    pub fn port(&self, port: u32) -> &Port<HeadersOf<T::Header, S>> {
        &self.ports.all()[port as usize].port
    }

    pub fn ports(&self) -> impl Iterator<Item = &Port<HeadersOf<T::Header, S>>> {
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
            credits: self.credits.as_deref_mut(),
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
        frame: Frame<HeadersOf<T::Header, S>>,
        out: &mut OutOf<T, A, S>,
    ) where
        T: MessageHandler<S::Message>,
    {
        let packet = match frame {
            Frame::Packet(packet) => packet,
            Frame::Pause { class, paused } => {
                let (_, mut calls) = self.parts(now, out);
                let at = &mut calls.below.ports[port as usize];
                let notify = at.notify;
                let (sends, mut wire) = at.parts(calls.below.out);
                sends.pause(now, class, paused, &mut wire);
                if notify != Notify::Never {
                    sends.arm(now, &mut wire);
                }
                (calls.transport).pause_changed(port, class, &mut calls.below);
                if calls.below.told {
                    self.settle(now, out);
                }
                return;
            }
            Frame::Credits(update, counts) => {
                let (_, mut calls) = self.parts(now, out);
                calls.below.credits(port, update, counts, calls.transport);
                if calls.below.told {
                    self.settle(now, out);
                }
                return;
            }
            // no host has a fiber to an optical circuit switch
            Frame::LossOfSignal { .. } | Frame::Connect(_) => return,
        };
        let dst = packet.dst;
        let (_, mut calls) = self.parts(now, out);
        calls.below.arrives(port, packet.class, packet.bytes);
        match packet.open() {
            Err(message) => calls.transport.message(port, message, &mut calls.below),
            Ok(_) if calls.below.ports[port as usize].address != dst => {
                return calls.below.out.lost(|| Loss::Unroutable { dst });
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
                let freed = calls
                    .below
                    .serve(port, |port, wire| port.tx_done(now, wire));
                calls.below.freed(port, freed, calls.transport);
            }
            Timer::Credits(port, update) => calls.below.due(port, update),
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
        outage: Outage,
        out: &mut OutOf<T, A, S>,
    ) {
        let (_, mut calls) = self.parts(now, out);
        if port as usize >= calls.below.ports.len() {
            return;
        }
        if let (true, Some(credits)) = (outage.drops(now), &mut calls.below.credits) {
            while credits.emptied(port).is_some() {}
        }
        let freed = calls
            .below
            .serve(port, |port, wire| port.link_down(now, outage, wire));
        let emptied = freed || outage.drops(now);
        calls.below.freed(port, emptied, calls.transport);
        calls.transport.link_changed(port, &mut calls.below);
        if calls.below.told {
            self.settle(now, out);
        }
    }
}

impl<T: Transport, A: Application, S: Program<T::Header>> Below<'_, T, A, S> {
    /// `next` may send one packet of `port`
    #[inline(always)]
    fn serve<R>(
        &mut self,
        port: u32,
        next: impl FnOnce(&mut PortIn<T, S>, &mut Onward<OutOf<T, A, S>>) -> R,
    ) -> R {
        let (at, mut wire) = self.ports[port as usize].parts(self.out);
        let before = at.counters().packets;
        let done = next(at, &mut wire);
        if let Some(credits) = &mut self.credits
            && at.counters().packets > before
        {
            credits.dequeued(self.now, port, at, &mut wire);
        }
        done
    }

    #[inline(always)]
    fn enqueue(&mut self, port: u32, packet: Packet<HeadersOf<T::Header, S>>) -> Admission {
        let (at, mut wire) = self.ports[port as usize].parts(self.out);
        match &mut self.credits {
            None => at.enqueue(self.now, packet, &mut wire),
            Some(credits) => credits.admit(self.now, port, at, packet, |_, _| u64::MAX, &mut wire),
        }
    }

    /// a packet has come in at `port`. a host has room for the next at once
    #[inline(always)]
    fn arrives(&mut self, port: u32, class: u8, bytes: u32) {
        if let Some(credits) = &mut self.credits {
            credits.arrives(port, class, bytes);
            if let Some(freed) = credits.passed() {
                let (at, mut wire) = self.ports[port as usize].parts(self.out);
                credits.free(self.now, freed, at, &mut wire);
            }
        }
    }

    /// a credit update has come to `port`: from the edge for control ordered sets, whose
    /// numbers come after those of the ports, or from that for packets
    fn credits(
        &mut self,
        from: u32,
        update: CreditUpdate,
        counts: CreditCounts,
        transport: &mut T,
    ) {
        let Some(credits) = &mut self.credits else {
            return;
        };
        let ports = self.ports.len() as u32;
        match update {
            CreditUpdate::Freed => {
                let port = from - ports;
                credits.returned(port, &mut self.ports[port as usize].port, counts);
                let now = self.now;
                let freed = self.serve(port, |port, wire| port.resume(now, wire));
                self.freed(port, freed, transport);
            }
            CreditUpdate::Consumed => {
                let (at, mut wire) = self.ports[from as usize].parts(self.out);
                credits.synchronized(self.now, from, at, counts, &mut wire);
            }
        }
    }

    fn due(&mut self, port: u32, update: CreditUpdate) {
        if let Some(credits) = &mut self.credits {
            let (at, mut wire) = self.ports[port as usize].parts(self.out);
            credits.due(self.now, port, update, at, &mut wire);
        }
    }

    fn notify(&mut self, port: u32, when: Notify) {
        let at = &mut self.ports[port as usize];
        at.notify = when;
        let (port, mut wire) = at.parts(self.out);
        port.arm(self.now, &mut wire);
    }

    fn freed(&mut self, port: u32, freed: bool, transport: &mut T) {
        let at = &mut self.ports[port as usize];
        if !freed || at.notify == Notify::Never {
            return;
        }
        if at.notify == Notify::Idle {
            if at.port.queue_length() > 0 {
                return;
            }
            // the last packet may have started just now
            let (sends, mut wire) = at.parts(self.out);
            if sends.arm(self.now, &mut wire) {
                return;
            }
        }
        at.notify = Notify::Never;
        transport.port_idle(port, self);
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
        self.enqueue(port, packet.seal(S::Shim::default()))
    }

    #[inline(always)]
    fn reply(&mut self, port: u32, packet: Packet<T::Header>) -> Admission {
        self.enqueue(port, packet.seal(S::reflect(&self.shim)))
    }

    #[inline(always)]
    fn signal(&self) -> Option<Signal> {
        S::signal(&self.shim)
    }

    fn queue_length(&self, port: u32) -> u64 {
        self.ports[port as usize].port.queue_length()
    }

    fn class_queue_length(&self, port: u32, class: u8) -> u64 {
        self.ports[port as usize].port.class_queue_length(class)
    }

    fn is_up(&self, port: u32) -> bool {
        self.ports[port as usize].port.is_up(self.now)
    }

    fn is_paused(&self, port: u32, class: u8) -> bool {
        self.ports[port as usize].port.is_paused(class)
    }

    fn is_idle(&self, port: u32) -> bool {
        self.ports[port as usize].port.is_idle(self.now)
    }

    fn notify_idle(&mut self, port: u32) {
        self.notify(port, Notify::Idle);
    }

    fn notify_sent(&mut self, port: u32) {
        self.notify(port, Notify::Sent);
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

impl<T: Transport, A: Application, S: Program<T::Header>> Host<A> for Calls<'_, T, A, S> {
    fn now(&self) -> Time {
        self.below.now
    }

    fn id(&self) -> HostId {
        self.below.id
    }

    fn start(&mut self, flow: Flow) {
        let (host, id) = (self.below.id.0, flow.id);
        assert!(
            flow.size > 0,
            "host {host} starts flow {id}, which has no bytes"
        );
        if let Some(last) = self.flows.last.replace(id).filter(|last| id <= *last) {
            panic!("host {host} starts flow {id} after flow {last}, and ids go up");
        }
        self.flows.started += 1;
        self.transport.start(flow, &mut self.below);
    }

    fn timer(&mut self, delay: Duration, timer: A::Timer) {
        self.below.out.timer(delay, Timer::App(timer));
    }

    fn record(&mut self, record: impl Fn() -> A::Record) {
        self.below.out.record(|| Record::App(record()));
    }
}
