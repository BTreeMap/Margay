//! an end of flows: one port and one transport

use super::packet::{Address, Packet};
use super::port::{Admission, Port};
use super::{Event, EventOf, OutboxOf, Record};
use crate::kernel::{Duration, Source, Time};
use std::hash::Hash;

/// the protocol at a host. the part of a network a study changes
pub trait Transport: Sized {
    /// what it adds to a packet
    type Header: Hash + Clone;
    /// what its timers tell it
    type Timer: Hash + Clone;
    /// what the inputs tell it
    type Start: Hash + Clone;
    /// what it writes to the trace
    type Record;

    /// an input event
    fn start(&mut self, start: Self::Start, nic: &mut Nic<Self>);
    /// a packet for this host
    fn receive(&mut self, packet: Packet<Self::Header>, nic: &mut Nic<Self>);
    /// a timer it set
    fn timer(&mut self, timer: Self::Timer, nic: &mut Nic<Self>);
    /// the port has nothing queued, after `Nic::pull`
    fn port_idle(&mut self, _nic: &mut Nic<Self>) {}
}

/// a host
#[derive(Clone)]
pub struct Host<T: Transport> {
    address: Address,
    port: Port<T::Header>,
    transport: T,
    notify: bool,
}

/// what a transport may do during one call
pub struct Nic<'a, T: Transport> {
    now: Time,
    address: Address,
    port: &'a mut Port<T::Header>,
    notify: &'a mut bool,
    out: &'a mut OutboxOf<T>,
}

impl<T: Transport> Host<T> {
    /// the host at `address`, sending through `port`
    pub fn new(address: Address, port: Port<T::Header>, transport: T) -> Host<T> {
        Host {
            address,
            port,
            transport,
            notify: false,
        }
    }

    /// its transport
    pub fn transport(&self) -> &T {
        &self.transport
    }

    /// its port
    pub fn port(&self) -> &Port<T::Header> {
        &self.port
    }

    pub(super) fn handle(
        &mut self,
        now: Time,
        _: Source,
        event: EventOf<T>,
        out: &mut OutboxOf<T>,
    ) {
        let Host {
            address,
            port,
            transport,
            notify,
        } = self;
        let mut nic = Nic {
            now,
            address: *address,
            port,
            notify,
            out,
        };
        match event {
            Event::Packet(packet) if packet.dst == nic.address => {
                transport.receive(packet, &mut nic)
            }
            Event::Packet(packet) => nic.out.record(|| Record::Unroutable { dst: packet.dst }),
            Event::Timer(timer) => transport.timer(timer, &mut nic),
            Event::Start(start) => transport.start(start, &mut nic),
            Event::TxDone(_) => {
                let freed = nic.port.tx_done(now, nic.out);
                nic.freed(freed, transport);
            }
            Event::LinkDown { until, packets, .. } => {
                let freed = nic.port.link_down(now, (until, packets), nic.out);
                nic.freed(freed, transport);
            }
            Event::Reconfigure { .. } => {}
        }
    }
}

impl<T: Transport> Nic<'_, T> {
    fn freed(&mut self, freed: bool, transport: &mut T) {
        if freed && *self.notify && self.port.queue_length() == 0 {
            *self.notify = false;
            transport.port_idle(self);
        }
    }

    /// time of the event
    pub fn now(&self) -> Time {
        self.now
    }

    /// address of this host
    pub fn address(&self) -> Address {
        self.address
    }

    /// hands a packet to the port
    pub fn send(&mut self, packet: Packet<T::Header>) -> Admission {
        self.port.enqueue(self.now, packet, self.out)
    }

    /// bytes queued at the port
    pub fn queue_length(&self) -> u64 {
        self.port.queue_length()
    }

    /// asks for `ready` when the packet on the wire has left and nothing is queued
    pub fn notify_idle(&mut self) {
        *self.notify = true;
        self.port.arm(self.now, self.out);
    }

    /// sets a timer
    pub fn timer(&mut self, delay: Duration, timer: T::Timer) {
        self.out.timer(delay, Event::Timer(timer));
    }

    /// writes to the trace
    pub fn record(&mut self, record: impl Fn() -> T::Record) {
        self.out.record(|| Record::Transport(record()));
    }
}
