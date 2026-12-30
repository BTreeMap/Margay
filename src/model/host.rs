//! a host: an application, a transport, and one port on each plane it attaches to

use super::app::{Application, Arrival, Host};
use super::cbfc::{CreditCounts, CreditUpdate, Credits};
use super::cuts::Cuts;
use super::directory::{Destination, DeviceId, Directory, HostId, OcsId, Source};
use super::packet::{Address, CONTROL, Connections, Control, Frame, Headers, Packet};
use super::port::{Admission, Outage, Port};
use super::program::{HeadersOf, Program, Signal};
use super::{Device, Input, InputOf, Loss, PortTimer, Record, RecordOf, Wire};
use crate::kernel::{Delivery, Duration, Effects, InboxOf, OutboxOf, Time, Timers};
use std::convert::Infallible;
use std::hash::Hash;
use std::marker::PhantomData;
use std::sync::Arc;

/// bytes for the application at another host. it may get a field: make one with `Flow::new`
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct Flow {
    pub dst: HostId,
    /// names it at its sender for the whole run, long after it has ended: late packets
    /// still carry the name. each flow a host starts has a higher id than the one before,
    /// or the host panics
    pub id: u32,
    /// payload bytes, 1 at least
    pub size: u64,
    /// traffic class of its data, at a transport with `Transport::FLOW_CLASSES`. none: the
    /// transport's own
    pub class: Option<u8>,
    /// what it means to the applications, which get it with the flow
    pub tag: u64,
}

impl Flow {
    pub const fn new(dst: HostId, id: u32, size: u64) -> Flow {
        Flow {
            dst,
            id,
            size,
            class: None,
            tag: 0,
        }
    }

    /// `T` can give it what it asks for
    pub(super) fn check<T: Transport>(&self) {
        assert!(
            self.class.is_none() || T::FLOW_CLASSES,
            "flow {} asks for a traffic class, and its transport picks them itself",
            self.id
        );
    }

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
    /// data goes in the class that `Flow::class` names. without it a flow that names one panics
    const FLOW_CLASSES: bool = false;

    /// `other` is that of the host before. parameters that are the same can be one copy for both,
    /// which stays in the cache
    fn share(&mut self, _other: &Self) {}
    /// the application has `flow` to send
    fn start<N: Nic<Self>>(&mut self, flow: Flow, nic: &mut N);
    /// `packet` came in at `port`
    fn receive<N: Nic<Self>>(&mut self, port: u32, packet: Packet<Self::Header>, nic: &mut N);
    fn timer<N: Nic<Self>>(&mut self, timer: Self::Timer, nic: &mut N);
    /// what `Nic::notify_idle` or `Nic::notify_empty` asked for has come true at `port`
    fn port_idle<N: Nic<Self>>(&mut self, _port: u32, _nic: &mut N) {}
    /// the link of `port` has gone down, or up before its time. one that comes up at the
    /// end of its time says so to a transport that asked for `port_idle`
    fn link_changed<N: Nic<Self>>(&mut self, _port: u32, _nic: &mut N) {}
}

/// a transport in a network whose programs send messages `M`. one that has nothing to do with
/// them writes `impl MessageHandler<M> for T {}`
pub trait MessageHandler<M>: Transport {
    /// a message for this host. gives it back if it is for the application
    fn message<N: Nic<Self>>(&mut self, _from: Source, message: M, _nic: &mut N) -> Option<M> {
        Some(message)
    }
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
    /// asks for `Transport::port_idle` once `port` has sent everything. nothing comes of it if
    /// it has already
    fn notify_idle(&mut self, port: u32);
    /// asks for `Transport::port_idle` once a packet has left `port` and it has none queued of one
    /// of `classes`, a bit each. the port picks the next packet after that call. a transport that
    /// has one packet of each class there leaves the choice of the class to the port, and no class
    /// holds up another
    fn notify_empty(&mut self, port: u32, classes: u32);
    fn timer(&mut self, delay: Duration, timer: T::Timer);
    fn record(&mut self, record: impl Fn() -> T::Record);
    /// tells the application that the transport is done with `flow`, which it started
    fn sent(&mut self, flow: Flow);
    /// tells the application that a flow has arrived in full
    fn received(&mut self, arrival: Arrival);
}

/// `T` and `A`: of the transport and of the application
#[derive(Clone)]
enum Timer<T, A> {
    Credits(u32, CreditUpdate),
    Transport(T),
    App(A),
}

impl<T, A> PortTimer for Timer<T, A> {
    fn credits(port: u32, update: CreditUpdate) -> Timer<T, A> {
        Timer::Credits(port, update)
    }
}

type TimerOf<T, A, M> = Timer<<T as Transport>::Timer, <A as Application<M>>::Timer>;

#[derive(Clone)]
pub struct HostNode<T: Transport, A: Application<S::Message> = (), S: Program<T::Header> = ()> {
    stack: Stack<T, A>,
    timers: Timers<TimerOf<T, A, S::Message>>,
    program: PhantomData<fn() -> S>,
}

/// all of a host but its timers
#[derive(Clone)]
struct Stack<T, A> {
    link: LinkLayer,
    transport: T,
    app: A,
    flows: Flows,
}

/// what is below the transport
#[derive(Clone)]
struct LinkLayer {
    id: HostId,
    ports: Ports,
    credits: Option<Box<Credits>>,
    directory: Arc<Directory>,
    /// what the transport told the application in the call being handled
    notices: Vec<Notice>,
    /// none until a cable is cut
    cuts: Option<Box<Cuts>>,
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
struct Attached {
    address: Address,
    port: Port,
    /// when the transport wants `port_idle`
    notify: Notify,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Notify {
    Never,
    /// once a packet has left and nothing is queued of one of these classes
    Empty(u32),
    /// once everything has
    Idle,
}

/// one port is held in the host itself: most hosts have one, and a pointer to follow is
/// a cache miss
#[allow(clippy::large_enum_variant)]
#[derive(Clone)]
enum Ports {
    One(Attached),
    Many(Box<[Attached]>),
}

impl Ports {
    #[inline(always)]
    fn all(&self) -> &[Attached] {
        match self {
            Ports::One(port) => std::slice::from_ref(port),
            Ports::Many(ports) => ports,
        }
    }

    /// the port that is due first (`Port::due`), and when
    #[inline(always)]
    fn due(&self) -> (u32, Time) {
        match self {
            Ports::One(port) => (0, port.port.due()),
            Ports::Many(ports) => {
                let dues = ports.iter().map(|port| port.port.due());
                let due = (0..).zip(dues).min_by_key(|(_, time)| *time);
                due.unwrap_or((0, Time::MAX))
            }
        }
    }
}

impl std::ops::Index<u32> for Ports {
    type Output = Attached;

    #[inline(always)]
    fn index(&self, port: u32) -> &Attached {
        &self.all()[port as usize]
    }
}

impl std::ops::IndexMut<u32> for Ports {
    #[inline(always)]
    fn index_mut(&mut self, port: u32) -> &mut Attached {
        let ports = match self {
            Ports::One(port) => std::slice::from_mut(port),
            Ports::Many(ports) => ports,
        };
        &mut ports[port as usize]
    }
}

#[derive(Clone, Copy)]
enum Notice {
    Sent(Flow),
    Received(Arrival),
}

type OutOf<'a, T, A, S> = Effects<
    'a,
    Frame,
    HeadersOf<<T as Transport>::Header, S>,
    TimerOf<T, A, <S as Program<<T as Transport>::Header>>::Message>,
    RecordOf<T, A, S>,
>;

/// the host below its transport, for one call
struct Below<'a, 'b, T: Transport, A: Application<S::Message>, S: Program<T::Header>> {
    now: Time,
    link: &'a mut LinkLayer,
    /// of the packet being received
    shim: S::Shim,
    out: &'a mut OutOf<'b, T, A, S>,
}

/// the host below its application, for one call
struct Calls<'a, 'b, T: Transport, A: Application<S::Message>, S: Program<T::Header>> {
    transport: &'a mut T,
    flows: &'a mut Flows,
    below: Below<'a, 'b, T, A, S>,
}

impl<T: Transport, A: Application<S::Message>, S: Program<T::Header>> HostNode<T, A, S> {
    /// each port with the address it attaches at. port `n` sends on outgoing edge `n` and
    /// hears incoming edge `n`
    pub(super) fn new(
        id: HostId,
        ports: Vec<(Address, Port)>,
        credits: Option<Box<Credits>>,
        (transport, app): (T, A),
        directory: Arc<Directory>,
    ) -> HostNode<T, A, S> {
        let numbered = Port::are_numbered(ports.iter().map(|(_, port)| port));
        assert!(numbered, "port n of a host has number n");
        let attached = |(address, port)| Attached {
            address,
            port,
            notify: Notify::Never,
        };
        let mut ports: Vec<_> = ports.into_iter().map(attached).collect();
        let ports = match ports.len() {
            1 => Ports::One(ports.remove(0)),
            _ => Ports::Many(ports.into()),
        };
        HostNode {
            stack: Stack {
                link: LinkLayer {
                    id,
                    ports,
                    credits,
                    directory,
                    notices: Vec::new(),
                    cuts: None,
                },
                transport,
                app,
                flows: Flows::default(),
            },
            timers: Timers::default(),
            program: PhantomData,
        }
    }

    pub fn transport(&self) -> &T {
        &self.stack.transport
    }

    pub fn app(&self) -> &A {
        &self.stack.app
    }

    /// as `Switch::credits_used`
    pub fn credits_used(&self, port: u32, class: u8) -> Option<u32> {
        self.stack.link.credits.as_ref()?.used(port, class)
    }

    /// flows the application has started and the transport is not done with. what is left
    /// when a run has no more events never ends: its packets were lost and nothing sends
    /// them again
    pub fn unfinished_flows(&self) -> usize {
        self.stack.flows.started - self.stack.flows.sent
    }

    /// panics if the host has no such port
    pub fn port(&self, port: u32) -> &Port {
        &self.stack.link.ports[port].port
    }

    pub fn ports(&self) -> impl Iterator<Item = &Port> {
        self.stack.link.ports.all().iter().map(|at| &at.port)
    }

    #[inline(always)]
    pub(super) fn visit(
        &mut self,
        inbox: &mut InboxOf<Device<T, A, S>>,
        out: &mut OutboxOf<Device<T, A, S>>,
    ) -> Time
    where
        T: MessageHandler<<S as Program<<T as Transport>::Header>>::Message>,
    {
        let timers = &mut self.timers;
        let mut stack = In::<T, A, S>(&mut self.stack, PhantomData);
        out.bodies.fetch(inbox);
        inbox.sort();
        // as `kernel::handle`, with the ports ahead of the timers
        loop {
            let (port, due) = stack.0.link.ports.due();
            let (input, timer, message) = (inbox.next_input(), timers.next(), inbox.next_message());
            let now = input.min(message).min(due).min(timer);
            if now > inbox.until() || out.has_violation() {
                return due.min(timer);
            }
            if now == input {
                if let Some((_, input)) = inbox.input() {
                    stack.input(now, input, &mut Effects::new(now, timers, out));
                }
            } else if now == message {
                if let Some(delivery) = inbox.message() {
                    stack.receive(&delivery, &mut Effects::new(now, timers, out));
                }
            } else {
                out.count_event(now);
                if now == due {
                    stack.tx_done(now, port, &mut Effects::new(now, timers, out));
                } else if let Some(timer) = timers.pop() {
                    stack.goes_off(now, timer, &mut Effects::new(now, timers, out));
                }
            }
        }
    }
}

/// a host in a network whose switches run `S`
struct In<'a, T, A, S>(&'a mut Stack<T, A>, PhantomData<fn() -> S>);

impl<T: Transport, A: Application<S::Message>, S: Program<T::Header>> In<'_, T, A, S> {
    fn input(&mut self, now: Time, input: InputOf<T, A, S>, out: &mut OutOf<T, A, S>) {
        match input {
            Input::App(input) => self.start(now, input, out),
            Input::LinkDown { port, outage } => self.link_down(now, port, outage, out),
            _ => {}
        }
    }

    fn parts<'a, 'b>(
        &'a mut self,
        now: Time,
        out: &'a mut OutOf<'b, T, A, S>,
    ) -> (&'a mut A, Calls<'a, 'b, T, A, S>) {
        let stack = &mut *self.0;
        let below = Below {
            now,
            link: &mut stack.link,
            shim: S::Shim::default(),
            out,
        };
        let calls = Calls {
            transport: &mut stack.transport,
            flows: &mut stack.flows,
            below,
        };
        (&mut stack.app, calls)
    }

    /// tells the application what the transport reported, and what that led to in turn
    #[inline(always)]
    fn settle(&mut self, now: Time, out: &mut OutOf<T, A, S>) {
        if !self.0.link.notices.is_empty() {
            self.report(now, out);
        }
    }

    #[inline(never)]
    fn report(&mut self, now: Time, out: &mut OutOf<T, A, S>) {
        let mut next = 0;
        while let Some(notice) = self.0.link.notices.get(next).copied() {
            next += 1;
            let (app, mut calls) = self.parts(now, out);
            match notice {
                Notice::Sent(flow) => {
                    calls.flows.sent += 1;
                    app.sent(flow, &mut calls);
                }
                Notice::Received(arrival) => app.received(arrival, &mut calls),
            }
        }
        self.0.link.notices.clear();
    }

    #[inline(always)]
    fn receive(&mut self, delivery: &Delivery<Frame>, out: &mut OutOf<T, A, S>)
    where
        T: MessageHandler<<S as Program<<T as Transport>::Header>>::Message>,
    {
        let (now, port) = (delivery.time, delivery.from.0);
        let (Frame::Packet(packet), Some(headers)) = (&delivery.message, delivery.body) else {
            return self.receive_control(delivery, out);
        };
        let headers = out.bodies().take(headers);
        let LinkLayer { cuts, ports, .. } = &self.0.link;
        if let Some(cuts) = cuts
            && cuts.matter(now)
            && cuts.hit(now, &ports[port].port, port, packet.bytes())
        {
            return out.lost(now, || Loss::corrupted(packet));
        }
        let (_, mut calls) = self.parts(now, out);
        calls.below.arrives(port, packet.class(), packet.bytes());
        let dst = packet.dst();
        match headers {
            _ if calls.below.link.ports[port].address != dst && dst != Address::LINK => {
                return calls.below.out.lost(now, || Loss::Unroutable { dst });
            }
            Headers::Message(message) => {
                let device = calls.below.link.directory.device(packet.src());
                let from = Source { port, device };
                if let Some(message) = calls.transport.message(from, message, &mut calls.below) {
                    let (app, mut calls) = self.parts(now, out);
                    app.message(from, message, &mut calls);
                }
            }
            Headers::Transport { header, shim } => {
                calls.below.shim = shim;
                let packet = packet.with(header);
                calls.transport.receive(port, packet, &mut calls.below);
            }
            Headers::Connect(_) => {}
        }
        self.settle(now, out);
    }

    /// what is no packet
    #[inline(never)]
    fn receive_control(&mut self, delivery: &Delivery<Frame>, out: &mut OutOf<T, A, S>) {
        let (now, port) = (delivery.time, delivery.from.0);
        let (_, mut calls) = self.parts(now, out);
        match delivery.message {
            Frame::Control(Control::Pause { class, paused }) => {
                let at = &mut calls.below.link.ports[port];
                let queue = at.port.queue_of(class);
                at.port.pause(now, queue, paused, calls.below.out);
                if at.notify != Notify::Never {
                    at.port.call_back(now, calls.below.out);
                }
            }
            Frame::Control(Control::Credits(update, counts)) => {
                calls.below.credits(port, update, counts, calls.transport);
            }
            // no host has a fiber to an optical circuit switch
            Frame::Control(Control::Connect(_) | Control::LossOfSignal { .. })
            | Frame::Packet(_) => {}
        }
        if let Some(headers) = delivery.body {
            out.free(headers);
        }
        self.settle(now, out);
    }

    fn goes_off(&mut self, now: Time, timer: TimerOf<T, A, S::Message>, out: &mut OutOf<T, A, S>) {
        let (app, mut calls) = self.parts(now, out);
        match timer {
            Timer::Transport(timer) => calls.transport.timer(timer, &mut calls.below),
            Timer::App(timer) => app.timer(timer, &mut calls),
            Timer::Credits(port, update) => calls.below.due(port, update),
        }
        self.settle(now, out);
    }

    #[inline(always)]
    fn tx_done(&mut self, now: Time, port: u32, out: &mut OutOf<T, A, S>) {
        let (_, mut calls) = self.parts(now, out);
        calls.below.sent(port, calls.transport);
        let freed = calls
            .below
            .serve(port, |port, wire| port.tx_done(now, wire));
        calls.below.freed(port, freed, calls.transport);
        self.settle(now, out);
    }

    fn start(&mut self, now: Time, input: A::Input, out: &mut OutOf<T, A, S>) {
        let (app, mut calls) = self.parts(now, out);
        app.input(input, &mut calls);
        self.settle(now, out);
    }

    fn link_down(&mut self, now: Time, port: u32, outage: Outage, out: &mut OutOf<T, A, S>) {
        let (_, mut calls) = self.parts(now, out);
        if port >= calls.below.ports() {
            return;
        }
        if let Outage::CableCut { until } = outage {
            let LinkLayer { cuts, ports, .. } = &mut *calls.below.link;
            let cuts = cuts.get_or_insert_default();
            cuts.begin(now, &ports[port].port, port, until);
        }
        if let (true, Some(credits)) = (outage.drops(now), &mut calls.below.link.credits) {
            while credits.emptied(port).is_some() {}
        }
        let freed = calls
            .below
            .serve(port, |port, wire| port.link_down(now, outage, wire));
        let emptied = freed || outage.drops(now);
        calls.below.freed(port, emptied, calls.transport);
        calls.transport.link_changed(port, &mut calls.below);
        self.settle(now, out);
    }
}

impl<'b, T: Transport, A: Application<S::Message>, S: Program<T::Header>> Below<'_, 'b, T, A, S> {
    /// `next` may send one packet of `port`
    #[inline(always)]
    fn serve<R>(
        &mut self,
        port: u32,
        next: impl FnOnce(&mut Port, &mut OutOf<'b, T, A, S>) -> R,
    ) -> R {
        let LinkLayer { ports, credits, .. } = &mut *self.link;
        let at = &mut ports[port].port;
        let before = at.counters().packets;
        let done = next(at, self.out);
        if let Some(credits) = credits
            && at.counters().packets > before
        {
            credits.dequeued(self.now, port, at, self.out);
        }
        done
    }

    /// the port to `device`, and where it attaches
    fn way(&self, device: DeviceId) -> (u32, Address) {
        let LinkLayer { id, directory, .. } = &*self.link;
        let way = directory.way(*id, device);
        way.unwrap_or_else(|| panic!("host {} has no way to {device:?}", id.0))
    }

    /// a packet that is not of the transport
    fn originate(
        &mut self,
        port: u32,
        (dst, class, bytes): (Address, u8, u32),
        headers: HeadersOf<T::Header, S>,
    ) {
        let src = self.link.ports[port].address;
        let packet = Packet {
            class,
            ..Packet::new(dst, src, bytes, headers)
        };
        self.queue(port, packet);
    }

    #[inline(always)]
    fn enqueue(&mut self, port: u32, packet: Packet<T::Header>, shim: S::Shim) -> Admission {
        self.queue(port, packet.seal(shim))
    }

    #[inline(always)]
    fn queue(&mut self, port: u32, packet: Packet<HeadersOf<T::Header, S>>) -> Admission {
        let (packet, headers) = packet.split();
        let headers = self.out.bodies().put(headers);
        let packet = (&packet, headers);
        let LinkLayer { ports, credits, .. } = &mut *self.link;
        let (at, limit) = (&mut ports[port].port, |_, _| u64::MAX);
        match credits {
            None => at.admit(
                self.now,
                at.queue_of(packet.0.class()),
                packet,
                limit,
                self.out,
            ),
            Some(credits) => credits.admit(self.now, port, at, packet, limit, self.out),
        }
    }

    /// a packet has come in at `port`. a host has room for the next at once
    #[inline(always)]
    fn arrives(&mut self, port: u32, class: u8, bytes: u32) {
        if let Some(credits) = &mut self.link.credits {
            credits.arrives(port, class, bytes);
            if let Some(freed) = credits.passed() {
                let at = &mut self.link.ports[port].port;
                credits.free(self.now, freed, at, self.out);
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
        let LinkLayer { ports, credits, .. } = &mut *self.link;
        let Some(credits) = credits else {
            return;
        };
        match update {
            CreditUpdate::Freed => {
                let port = from - ports.all().len() as u32;
                credits.returned(port, &mut ports[port].port, counts);
                let now = self.now;
                let freed = self.serve(port, |port, wire| port.resume(now, wire));
                self.freed(port, freed, transport);
            }
            CreditUpdate::Consumed => {
                let at = &mut ports[from].port;
                credits.synchronized(self.now, from, at, counts, self.out);
            }
        }
    }

    fn due(&mut self, port: u32, update: CreditUpdate) {
        if let Some(credits) = &mut self.link.credits {
            let at = &mut self.link.ports[port].port;
            credits.due(self.now, port, update, at, self.out);
        }
    }

    fn notify(&mut self, port: u32, when: Notify) {
        let at = &mut self.link.ports[port];
        at.notify = when;
        at.port.call_back(self.now, self.out);
    }

    /// a packet may have left `port`, which is about to pick the next: what the transport sends
    /// takes part. if nothing is queued `freed` is soon enough
    #[inline(always)]
    fn sent(&mut self, port: u32, transport: &mut T) {
        let at = &mut self.link.ports[port];
        if let Notify::Empty(classes) = at.notify
            && at.port.queue_length() > 0
            && at.port.lacks(classes)
            && at.port.has_sent(self.now)
        {
            at.notify = Notify::Never;
            transport.port_idle(port, self);
        }
    }

    fn freed(&mut self, port: u32, freed: bool, transport: &mut T) {
        let at = &mut self.link.ports[port];
        if !freed || at.notify == Notify::Never {
            return;
        }
        let waits = at.port.queue_length() > 0;
        if at.notify == Notify::Idle && waits {
            return;
        }
        // a packet may have started just now
        if at.port.call_back(self.now, self.out) || waits {
            return;
        }
        at.notify = Notify::Never;
        transport.port_idle(port, self);
    }
}

impl<T: Transport, A: Application<S::Message>, S: Program<T::Header>> Nic<T>
    for Below<'_, '_, T, A, S>
{
    fn now(&self) -> Time {
        self.now
    }

    fn host(&self) -> HostId {
        self.link.id
    }

    fn ports(&self) -> u32 {
        self.link.ports.all().len() as u32
    }

    fn address(&self, port: u32) -> Address {
        self.link.ports[port].address
    }

    fn directory(&self) -> &Directory {
        &self.link.directory
    }

    #[inline(always)]
    fn send(&mut self, port: u32, packet: Packet<T::Header>) -> Admission {
        self.enqueue(port, packet, S::Shim::default())
    }

    #[inline(always)]
    fn reply(&mut self, port: u32, packet: Packet<T::Header>) -> Admission {
        self.enqueue(port, packet, S::reflect(&self.shim))
    }

    #[inline(always)]
    fn signal(&self) -> Option<Signal> {
        S::signal(&self.shim)
    }

    fn queue_length(&self, port: u32) -> u64 {
        self.link.ports[port].port.queue_length()
    }

    fn class_queue_length(&self, port: u32, class: u8) -> u64 {
        let port = &self.link.ports[port].port;
        port.class_queue_length(port.queue_of(class))
    }

    fn is_up(&self, port: u32) -> bool {
        self.link.ports[port].port.is_up(self.now)
    }

    fn notify_idle(&mut self, port: u32) {
        self.notify(port, Notify::Idle);
    }

    fn notify_empty(&mut self, port: u32, classes: u32) {
        let queues = self.link.ports[port].port.queues_of(classes);
        self.notify(port, Notify::Empty(queues));
    }

    fn timer(&mut self, delay: Duration, timer: T::Timer) {
        self.out.timer(delay, Timer::Transport(timer));
    }

    fn record(&mut self, record: impl Fn() -> T::Record) {
        self.out.record(|| Record::Transport(record()));
    }

    fn sent(&mut self, flow: Flow) {
        self.link.notices.push(Notice::Sent(flow));
    }

    fn received(&mut self, arrival: Arrival) {
        self.link.notices.push(Notice::Received(arrival));
    }
}

impl<T, A, S> Host<A, S::Message> for Calls<'_, '_, T, A, S>
where
    T: Transport,
    A: Application<S::Message>,
    S: Program<T::Header>,
{
    fn now(&self) -> Time {
        self.below.now
    }

    fn id(&self) -> HostId {
        self.below.link.id
    }

    fn start(&mut self, flow: Flow) {
        let (host, id) = (self.below.link.id.0, flow.id);
        assert!(
            flow.size > 0,
            "host {host} starts flow {id}, which has no bytes"
        );
        if let Some(last) = self.flows.last.replace(id).filter(|last| id <= *last) {
            panic!("host {host} starts flow {id} after flow {last}, and ids go up");
        }
        self.flows.started += 1;
        flow.check::<T>();
        self.transport.start(flow, &mut self.below);
    }

    fn send_message(
        &mut self,
        to: impl Into<Destination>,
        class: u8,
        bytes: u32,
        message: S::Message,
    ) {
        let (port, dst) = match to.into() {
            Destination::Port(port) => (port, Address::LINK),
            Destination::Device(device) => self.below.way(device),
        };
        (self.below).originate(port, (dst, class, bytes), Headers::Message(message));
    }

    fn connect(&mut self, ocs: OcsId, connections: Connections) {
        let (port, dst) = self.below.way(ocs.into());
        let bytes = CONTROL + 8 * connections.len() as u32;
        (self.below).originate(port, (dst, 0, bytes), Headers::Connect(connections));
    }

    fn timer(&mut self, delay: Duration, timer: A::Timer) {
        self.below.out.timer(delay, Timer::App(timer));
    }

    fn record(&mut self, record: impl Fn() -> A::Record) {
        self.below.out.record(|| Record::App(record()));
    }
}
