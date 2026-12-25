//! a host: a transport, and one port on each plane it attaches to

use super::packet::{Address, Packet};
use super::port::{Admission, Port, WhileDown};
use super::{Out, Record, Timer};
use crate::kernel::{Duration, Time};
use std::hash::Hash;

/// the protocol at a host. a port is named by its number at the host
pub trait Transport: Sized {
    type Header: Hash + Clone;
    type Timer: Hash + Clone;
    /// input event: what starts a flow
    type Start: Hash + Clone;
    type Record;

    fn start(&mut self, start: Self::Start, nic: &mut Nic<Self>);
    /// `packet` came in at `port`
    fn receive(&mut self, port: u32, packet: Packet<Self::Header>, nic: &mut Nic<Self>);
    fn timer(&mut self, timer: Self::Timer, nic: &mut Nic<Self>);
    /// `port` is idle, after `Nic::notify_idle`
    fn port_idle(&mut self, _port: u32, _nic: &mut Nic<Self>) {}
}

#[derive(Clone)]
pub struct Host<T: Transport> {
    ports: Box<[Attached<T::Header>]>,
    transport: T,
}

#[derive(Clone)]
struct Attached<H> {
    address: Address,
    port: Port<H>,
    /// the transport asked for `port_idle`
    notify: bool,
}

/// what a transport may do during one call. a port number the host does not have panics
pub struct Nic<'a, T: Transport> {
    now: Time,
    ports: &'a mut [Attached<T::Header>],
    out: &'a mut OutOf<T>,
}

type OutOf<T> = Out<<T as Transport>::Header, <T as Transport>::Timer, <T as Transport>::Record>;

impl<T: Transport> Host<T> {
    /// each port with the address it attaches at. port `n` sends on outgoing edge `n` and
    /// hears incoming edge `n`
    pub fn new(ports: Vec<(Address, Port<T::Header>)>, transport: T) -> Host<T> {
        let attached = |(address, port)| Attached {
            address,
            port,
            notify: false,
        };
        Host {
            ports: ports.into_iter().map(attached).collect(),
            transport,
        }
    }

    pub fn transport(&self) -> &T {
        &self.transport
    }

    /// panics if the host has no such port
    pub fn port(&self, port: u32) -> &Port<T::Header> {
        &self.ports[port as usize].port
    }

    fn nic<'a>(&'a mut self, now: Time, out: &'a mut OutOf<T>) -> (&'a mut T, Nic<'a, T>) {
        let nic = Nic {
            now,
            ports: &mut self.ports,
            out,
        };
        (&mut self.transport, nic)
    }

    pub(super) fn receive(
        &mut self,
        now: Time,
        port: u32,
        packet: Packet<T::Header>,
        out: &mut OutOf<T>,
    ) {
        if (self.ports.get(port as usize)).is_none_or(|at| at.address != packet.dst) {
            return out.record(|| Record::Unroutable { dst: packet.dst });
        }
        let (transport, mut nic) = self.nic(now, out);
        transport.receive(port, packet, &mut nic);
    }

    pub(super) fn timer(&mut self, now: Time, timer: Timer<T::Timer>, out: &mut OutOf<T>) {
        let (transport, mut nic) = self.nic(now, out);
        match timer {
            Timer::Transport(timer) => transport.timer(timer, &mut nic),
            Timer::TxDone(port) => {
                let freed = nic.ports[port as usize].port.tx_done(now, nic.out);
                nic.freed(port, freed, transport);
            }
        }
    }

    pub(super) fn start(&mut self, now: Time, start: T::Start, out: &mut OutOf<T>) {
        let (transport, mut nic) = self.nic(now, out);
        transport.start(start, &mut nic);
    }

    pub(super) fn link_down(
        &mut self,
        now: Time,
        port: u32,
        down: (Time, WhileDown),
        out: &mut OutOf<T>,
    ) {
        let (transport, mut nic) = self.nic(now, out);
        let Some(at) = nic.ports.get_mut(port as usize) else {
            return;
        };
        let freed = at.port.link_down(now, down, nic.out);
        nic.freed(port, freed, transport);
    }
}

impl<T: Transport> Nic<'_, T> {
    fn freed(&mut self, port: u32, freed: bool, transport: &mut T) {
        let at = &mut self.ports[port as usize];
        if freed && at.notify && at.port.queue_length() == 0 {
            at.notify = false;
            transport.port_idle(port, self);
        }
    }

    pub fn now(&self) -> Time {
        self.now
    }

    pub fn ports(&self) -> u32 {
        self.ports.len() as u32
    }

    /// where `port` attaches: the source address of what it sends
    pub fn address(&self, port: u32) -> Address {
        self.ports[port as usize].address
    }

    pub fn send(&mut self, port: u32, packet: Packet<T::Header>) -> Admission {
        (self.ports[port as usize].port).enqueue(self.now, packet, self.out)
    }

    /// queue length of `port`, in bytes
    pub fn queue_length(&self, port: u32) -> u64 {
        self.ports[port as usize].port.queue_length()
    }

    /// asks for `Transport::port_idle` once `port` has sent everything
    pub fn notify_idle(&mut self, port: u32) {
        let at = &mut self.ports[port as usize];
        at.notify = true;
        at.port.arm(self.now, self.out);
    }

    pub fn timer(&mut self, delay: Duration, timer: T::Timer) {
        self.out.timer(delay, Timer::Transport(timer));
    }

    pub fn record(&mut self, record: impl Fn() -> T::Record) {
        self.out.record(|| Record::Transport(record()));
    }
}
