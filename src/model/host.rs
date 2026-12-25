//! an end of flows: one port and one transport

use super::frame::{Address, Frame};
use super::port::{Offer, Port};
use super::{OutboxOf, Record, Signal, SignalOf};
use crate::kernel::{Duration, Source, Time};
use std::hash::Hash;

/// the protocol at a host. the part of a network a study changes
pub trait Transport: Sized {
    /// what it adds to a frame
    type Header: Hash + Clone;
    /// what its timers tell it
    type Wake: Hash + Clone;
    /// what the inputs tell it
    type Start: Hash + Clone;
    /// what it writes to the trace
    type Record;

    /// an input event
    fn start(&mut self, start: Self::Start, nic: &mut Nic<Self>);
    /// a frame for this host
    fn receive(&mut self, frame: Frame<Self::Header>, nic: &mut Nic<Self>);
    /// a timer it set
    fn wake(&mut self, wake: Self::Wake, nic: &mut Nic<Self>);
    /// the port has nothing queued, after `Nic::pull`
    fn ready(&mut self, _nic: &mut Nic<Self>) {}
}

/// a host
#[derive(Clone)]
pub struct Host<T: Transport> {
    address: Address,
    port: Port<T::Header>,
    transport: T,
    pulled: bool,
}

/// what a transport may do during one call
pub struct Nic<'a, T: Transport> {
    now: Time,
    address: Address,
    port: &'a mut Port<T::Header>,
    pulled: &'a mut bool,
    out: &'a mut OutboxOf<T>,
}

impl<T: Transport> Host<T> {
    /// the host at `address`, sending through `port`
    pub fn new(address: Address, port: Port<T::Header>, transport: T) -> Host<T> {
        Host {
            address,
            port,
            transport,
            pulled: false,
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
        signal: SignalOf<T>,
        out: &mut OutboxOf<T>,
    ) {
        let Host {
            address,
            port,
            transport,
            pulled,
        } = self;
        let mut nic = Nic {
            now,
            address: *address,
            port,
            pulled,
            out,
        };
        match signal {
            Signal::Frame(frame) if frame.to == nic.address => transport.receive(frame, &mut nic),
            Signal::Frame(frame) => nic.out.record(|| Record::Unroutable { to: frame.to }),
            Signal::Wake(wake) => transport.wake(wake, &mut nic),
            Signal::Start(start) => transport.start(start, &mut nic),
            Signal::Free(_) => {
                let freed = nic.port.free(now, nic.out);
                nic.freed(freed, transport);
            }
            Signal::Down { until, frames, .. } => {
                let freed = nic.port.down(now, (until, frames), nic.out);
                nic.freed(freed, transport);
            }
            Signal::Circuit { .. } => {}
        }
    }
}

impl<T: Transport> Nic<'_, T> {
    fn freed(&mut self, freed: bool, transport: &mut T) {
        if freed && *self.pulled && self.port.backlog() == 0 {
            *self.pulled = false;
            transport.ready(self);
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

    /// hands a frame to the port
    pub fn send(&mut self, frame: Frame<T::Header>) -> Offer {
        self.port.offer(self.now, frame, self.out)
    }

    /// bytes queued at the port
    pub fn backlog(&self) -> u64 {
        self.port.backlog()
    }

    /// asks for `ready` when the frame on the wire has left and nothing is queued
    pub fn pull(&mut self) {
        *self.pulled = true;
        self.port.arm(self.now, self.out);
    }

    /// sets a timer
    pub fn wake(&mut self, delay: Duration, wake: T::Wake) {
        self.out.timer(delay, Signal::Wake(wake));
    }

    /// writes to the trace
    pub fn record(&mut self, record: impl Fn() -> T::Record) {
        self.out.record(|| Record::Transport(record()));
    }
}
