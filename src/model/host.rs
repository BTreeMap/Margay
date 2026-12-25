//! a host: one port and one transport

use super::packet::{Address, Packet};
use super::port::{Admission, Port, WhileDown};
use super::{Out, Record, Timer};
use crate::kernel::{Duration, Time};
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
    out: &'a mut OutOf<T>,
}

type OutOf<T> = Out<<T as Transport>::Header, <T as Transport>::Timer, <T as Transport>::Record>;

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

    fn nic<'a>(&'a mut self, now: Time, out: &'a mut OutOf<T>) -> (&'a mut T, Nic<'a, T>) {
        let nic = Nic {
            now,
            address: self.address,
            port: &mut self.port,
            notify: &mut self.notify,
            out,
        };
        (&mut self.transport, nic)
    }

    pub(super) fn receive(&mut self, now: Time, packet: Packet<T::Header>, out: &mut OutOf<T>) {
        if packet.dst != self.address {
            return out.record(|| Record::Unroutable { dst: packet.dst });
        }
        let (transport, mut nic) = self.nic(now, out);
        transport.receive(packet, &mut nic);
    }

    pub(super) fn timer(&mut self, now: Time, timer: Timer<T::Timer>, out: &mut OutOf<T>) {
        let (transport, mut nic) = self.nic(now, out);
        match timer {
            Timer::Transport(timer) => transport.timer(timer, &mut nic),
            Timer::TxDone(_) => {
                let freed = nic.port.tx_done(now, nic.out);
                nic.freed(freed, transport);
            }
        }
    }

    pub(super) fn start(&mut self, now: Time, start: T::Start, out: &mut OutOf<T>) {
        let (transport, mut nic) = self.nic(now, out);
        transport.start(start, &mut nic);
    }

    pub(super) fn link_down(&mut self, now: Time, down: (Time, WhileDown), out: &mut OutOf<T>) {
        let (transport, mut nic) = self.nic(now, out);
        let freed = nic.port.link_down(now, down, nic.out);
        nic.freed(freed, transport);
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
        self.out.timer(delay, Timer::Transport(timer));
    }

    pub fn record(&mut self, record: impl Fn() -> T::Record) {
        self.out.record(|| Record::Transport(record()));
    }
}
