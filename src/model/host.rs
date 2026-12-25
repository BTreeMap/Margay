//! a host: one port and one transport

use super::packet::{Address, Packet};
use super::port::{Admission, Port};
use super::{Event, EventOf, OutboxOf, Record};
use crate::kernel::{Duration, Source, Time};
use std::hash::Hash;

/// the protocol at a host
pub trait Transport: Sized {
    type Header: Hash + Clone;
    type Timer: Hash + Clone;
    /// input event: what starts a flow
    type Start: Hash + Clone;
    type Record;

    fn start(&mut self, start: Self::Start, nic: &mut Nic<Self>);
    fn receive(&mut self, packet: Packet<Self::Header>, nic: &mut Nic<Self>);
    fn timer(&mut self, timer: Self::Timer, nic: &mut Nic<Self>);
    /// the port is idle, after `Nic::notify_idle`
    fn port_idle(&mut self, _nic: &mut Nic<Self>) {}
}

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
    pub fn new(address: Address, port: Port<T::Header>, transport: T) -> Host<T> {
        Host {
            address,
            port,
            transport,
            notify: false,
        }
    }

    pub fn transport(&self) -> &T {
        &self.transport
    }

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

    pub fn now(&self) -> Time {
        self.now
    }

    pub fn address(&self) -> Address {
        self.address
    }

    pub fn send(&mut self, packet: Packet<T::Header>) -> Admission {
        self.port.enqueue(self.now, packet, self.out)
    }

    /// queue length of its port, in bytes
    pub fn queue_length(&self) -> u64 {
        self.port.queue_length()
    }

    /// asks for `Transport::port_idle` once the port has sent everything
    pub fn notify_idle(&mut self) {
        *self.notify = true;
        self.port.arm(self.now, self.out);
    }

    pub fn timer(&mut self, delay: Duration, timer: T::Timer) {
        self.out.timer(delay, Event::Timer(timer));
    }

    pub fn record(&mut self, record: impl Fn() -> T::Record) {
        self.out.record(|| Record::Transport(record()));
    }
}
