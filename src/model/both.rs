//! two transports at every host, such as TCP beside RoCEv2: each flow goes by one of them. a
//! port has the packets of both in its queues, and the scheduler of its classes shares it

use super::directory::{Directory, HostId};
use super::host::{Flow, Nic, Transport};
use super::packet::{Address, Packet};
use super::port::Admission;
use super::program::Signal;
use crate::kernel::{Duration, Time};

#[derive(Clone)]
pub struct Both<A, B> {
    first: Side<A>,
    second: Side<B>,
    is_first: fn(&Flow) -> bool,
}

/// a header, a timer or a record of one of them
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Either<A, B> {
    First(A),
    Second(B),
}

#[derive(Clone)]
struct Side<T> {
    transport: T,
    /// bit `c`: it has sent packets of class `c`
    classes: u32,
    /// ports it wants `port_idle` of. true: whatever is queued
    waits: Vec<(u32, bool)>,
}

/// the host as one of the transports sees it. `W`: the whole
struct Below<'a, T: Transport, W: Transport, N> {
    nic: &'a mut N,
    classes: &'a mut u32,
    waits: &'a mut Vec<(u32, bool)>,
    wrap: Wrap<T, W>,
}

struct Wrap<T: Transport, W: Transport> {
    header: fn(T::Header) -> W::Header,
    timer: fn(T::Timer) -> W::Timer,
    record: fn(T::Record) -> W::Record,
}

impl<T: Transport, W: Transport> Clone for Wrap<T, W> {
    fn clone(&self) -> Self {
        *self
    }
}

impl<T: Transport, W: Transport> Copy for Wrap<T, W> {}

impl<A, B> Both<A, B> {
    /// `first` has the flows for which `is_first` says so, and `second` the others. each has
    /// traffic classes of its own, or one waits behind the packets of the other
    pub fn new(first: A, second: B, is_first: fn(&Flow) -> bool) -> Both<A, B> {
        Both {
            first: Side::new(first),
            second: Side::new(second),
            is_first,
        }
    }

    pub fn first(&self) -> &A {
        &self.first.transport
    }

    pub fn second(&self) -> &B {
        &self.second.transport
    }
}

impl<T> Side<T> {
    fn new(transport: T) -> Side<T> {
        Side {
            transport,
            classes: 0,
            waits: Vec::new(),
        }
    }

    fn parts<'a, W: Transport, N>(
        &'a mut self,
        wrap: Wrap<T, W>,
        nic: &'a mut N,
    ) -> (&'a mut T, Below<'a, T, W, N>)
    where
        T: Transport,
    {
        let below = Below {
            nic,
            classes: &mut self.classes,
            waits: &mut self.waits,
            wrap,
        };
        (&mut self.transport, below)
    }

    /// a packet has left `port`
    fn sent<W: Transport, N: Nic<W>>(&mut self, port: u32, wrap: Wrap<T, W>, nic: &mut N)
    where
        T: Transport,
    {
        let (transport, mut below) = self.parts(wrap, nic);
        if let Some(place) = below.waits.iter().position(|(at, _)| *at == port)
            && (below.waits[place].1 || Nic::<T>::queue_length(&below, port) == 0)
        {
            below.waits.swap_remove(place);
            transport.port_idle(port, &mut below);
        }
    }

    /// asks for `sent`, of the ports where it is to come after the next packet (`next`), or of
    /// the others: with nothing of the other transport queued it comes once the port is idle,
    /// as if this one were alone
    fn ask<W: Transport, N: Nic<W>>(&mut self, next: bool, wrap: Wrap<T, W>, nic: &mut N)
    where
        T: Transport,
    {
        for place in 0..self.waits.len() {
            let (port, sent) = self.waits[place];
            let own = Nic::<T>::queue_length(&self.parts(wrap, nic).1, port);
            match (sent || nic.queue_length(port) > own, next) {
                (true, true) => nic.notify_sent(port),
                (false, false) => nic.notify_idle(port),
                _ => {}
            }
        }
    }
}

impl<A: Transport, B: Transport> Both<A, B> {
    const FIRST: Wrap<A, Both<A, B>> = Wrap {
        header: Either::First,
        timer: Either::First,
        record: Either::First,
    };
    const SECOND: Wrap<B, Both<A, B>> = Wrap {
        header: Either::Second,
        timer: Either::Second,
        record: Either::Second,
    };

    /// after each call. where the two ask for one port, the earlier counts
    fn ask<N: Nic<Self>>(&mut self, nic: &mut N) {
        for next in [false, true] {
            self.first.ask(next, Self::FIRST, nic);
            self.second.ask(next, Self::SECOND, nic);
        }
    }
}

impl<A: Transport, B: Transport> Transport for Both<A, B> {
    type Header = Either<A::Header, B::Header>;
    type Timer = Either<A::Timer, B::Timer>;
    type Record = Either<A::Record, B::Record>;

    const SYMMETRIC_ROUTING: bool = A::SYMMETRIC_ROUTING || B::SYMMETRIC_ROUTING;

    fn share(&mut self, other: &Self) {
        self.first.transport.share(&other.first.transport);
        self.second.transport.share(&other.second.transport);
    }

    fn start<N: Nic<Self>>(&mut self, flow: Flow, nic: &mut N) {
        if (self.is_first)(&flow) {
            let (transport, mut below) = self.first.parts(Self::FIRST, nic);
            transport.start(flow, &mut below);
        } else {
            let (transport, mut below) = self.second.parts(Self::SECOND, nic);
            transport.start(flow, &mut below);
        }
        self.ask(nic);
    }

    fn receive<N: Nic<Self>>(&mut self, port: u32, packet: Packet<Self::Header>, nic: &mut N) {
        let bare = packet.with(());
        match packet.header {
            Either::First(header) => {
                let (transport, mut below) = self.first.parts(Self::FIRST, nic);
                transport.receive(port, bare.with(header), &mut below);
            }
            Either::Second(header) => {
                let (transport, mut below) = self.second.parts(Self::SECOND, nic);
                transport.receive(port, bare.with(header), &mut below);
            }
        }
        self.ask(nic);
    }

    fn timer<N: Nic<Self>>(&mut self, timer: Self::Timer, nic: &mut N) {
        match timer {
            Either::First(timer) => {
                let (transport, mut below) = self.first.parts(Self::FIRST, nic);
                transport.timer(timer, &mut below);
            }
            Either::Second(timer) => {
                let (transport, mut below) = self.second.parts(Self::SECOND, nic);
                transport.timer(timer, &mut below);
            }
        }
        self.ask(nic);
    }

    fn port_idle<N: Nic<Self>>(&mut self, port: u32, nic: &mut N) {
        self.first.sent(port, Self::FIRST, nic);
        self.second.sent(port, Self::SECOND, nic);
        self.ask(nic);
    }

    fn pause_changed<N: Nic<Self>>(&mut self, port: u32, class: u8, nic: &mut N) {
        let (transport, mut below) = self.first.parts(Self::FIRST, nic);
        transport.pause_changed(port, class, &mut below);
        let (transport, mut below) = self.second.parts(Self::SECOND, nic);
        transport.pause_changed(port, class, &mut below);
        self.ask(nic);
    }

    fn link_changed<N: Nic<Self>>(&mut self, port: u32, nic: &mut N) {
        let (transport, mut below) = self.first.parts(Self::FIRST, nic);
        transport.link_changed(port, &mut below);
        let (transport, mut below) = self.second.parts(Self::SECOND, nic);
        transport.link_changed(port, &mut below);
        self.ask(nic);
    }
}

impl<T: Transport, W: Transport, N: Nic<W>> Below<'_, T, W, N> {
    fn notify(&mut self, port: u32, sent: bool) {
        self.waits.retain(|(at, _)| *at != port);
        self.waits.push((port, sent));
    }
}

impl<T: Transport, W: Transport, N: Nic<W>> Nic<T> for Below<'_, T, W, N> {
    fn now(&self) -> Time {
        self.nic.now()
    }

    fn host(&self) -> HostId {
        self.nic.host()
    }

    fn ports(&self) -> u32 {
        self.nic.ports()
    }

    fn address(&self, port: u32) -> Address {
        self.nic.address(port)
    }

    fn directory(&self) -> &Directory {
        self.nic.directory()
    }

    fn send(&mut self, port: u32, packet: Packet<T::Header>) -> Admission {
        *self.classes |= 1 << packet.class;
        self.nic.send(port, packet.map(self.wrap.header))
    }

    fn reply(&mut self, port: u32, packet: Packet<T::Header>) -> Admission {
        *self.classes |= 1 << packet.class;
        self.nic.reply(port, packet.map(self.wrap.header))
    }

    fn signal(&self) -> Option<Signal> {
        self.nic.signal()
    }

    /// of its own packets
    fn queue_length(&self, port: u32) -> u64 {
        let (mut classes, mut bytes) = (*self.classes, 0);
        while classes > 0 {
            bytes += (self.nic).class_queue_length(port, classes.trailing_zeros() as u8);
            classes &= classes - 1;
        }
        bytes
    }

    fn class_queue_length(&self, port: u32, class: u8) -> u64 {
        self.nic.class_queue_length(port, class)
    }

    fn is_up(&self, port: u32) -> bool {
        self.nic.is_up(port)
    }

    fn is_paused(&self, port: u32, class: u8) -> bool {
        self.nic.is_paused(port, class)
    }

    fn is_idle(&self, port: u32) -> bool {
        self.nic.is_idle(port)
    }

    /// idle but for what the other has queued
    fn notify_idle(&mut self, port: u32) {
        self.notify(port, false);
    }

    fn notify_sent(&mut self, port: u32) {
        self.notify(port, true);
    }

    fn timer(&mut self, delay: Duration, timer: T::Timer) {
        self.nic.timer(delay, (self.wrap.timer)(timer));
    }

    fn record(&mut self, record: impl Fn() -> T::Record) {
        let wrap = self.wrap.record;
        self.nic.record(|| wrap(record()));
    }

    fn sent(&mut self, flow: Flow) {
        self.nic.sent(flow);
    }

    fn received(&mut self, src: HostId, id: u32) {
        self.nic.received(src, id);
    }
}
