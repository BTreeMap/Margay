//! the switch as its program sees it, and the ways in which its events are carried out

use super::hardware::Hardware;
use super::{NOWHERE, Timer};
use crate::kernel::{Duration, Store, Time};
use crate::model::directory::Destination;
use crate::model::packet::{
    Address, CONTROL, Connections, Control, Descriptor, Fields, Headers, Packet, SwitchId,
};
use crate::model::port::{Admission, HeldBy, Port};
use crate::model::program::{Asic, HeadersOf, Program};
use crate::model::random::Random;
use crate::model::routes::Routes;
use crate::model::{Loss, Wire};

/// how the events of a switch are carried out: all of them in order (`InOrder`), or those of each
/// port by themselves (`Independent`)
pub(super) trait Execution<H, S: Program<H>>: Wire<Shim = S::Shim> {
    fn headers(&mut self) -> &mut Store<HeadersOf<H, S>>;
    /// `Wire::lost` with a lane for the record
    fn lost_at(&mut self, at: (Time, u32), loss: impl Fn() -> Loss);
    fn timer(&mut self, delay: Duration, timer: Timer<S::Timer>);
    fn record(&mut self, record: impl Fn() -> S::Record);
    /// brings `port` up to the event that is being handled: what comes before that is done
    #[inline(always)]
    fn catch_up(&mut self, _: &mut Hardware<H, S>, _port: u32) {}
    /// brings all ports up to it. from here on they have an effect on each other
    #[inline(always)]
    fn join(&mut self, _: &mut Hardware<H, S>) {}
    /// a packet is about to be queued at `port`
    #[inline(always)]
    fn prepare(&mut self, _: &mut Hardware<H, S>, _port: u32) {}
    /// the packet is for the queues of `port`. gives it back if it is to go there now
    #[inline(always)]
    fn defer(
        &mut self,
        _: &mut Hardware<H, S>,
        _port: u32,
        packet: Descriptor<S::Shim>,
    ) -> Option<Descriptor<S::Shim>> {
        Some(packet)
    }
}

/// for one call
pub(super) struct AsicContext<'a, H, S: Program<H>, E> {
    now: Time,
    /// the port and class the packet being handled came in with
    from: (u32, u8),
    hardware: &'a mut Hardware<H, S>,
    out: &'a mut E,
}

impl<'a, H, S: Program<H>, E: Execution<H, S>> AsicContext<'a, H, S, E> {
    #[inline(always)]
    pub fn new(
        now: Time,
        from: (u32, u8),
        hardware: &'a mut Hardware<H, S>,
        out: &'a mut E,
    ) -> AsicContext<'a, H, S, E> {
        AsicContext {
            now,
            from,
            hardware,
            out,
        }
    }

    fn hold_queue(&mut self, port: u32, class: u8, held: bool) {
        self.out.prepare(self.hardware, port);
        let by = (port, HeldBy::Program);
        self.hardware.pause(self.now, by, (class, held), self.out);
    }

    fn own(&self) -> Address {
        Address::of(SwitchId(self.hardware.number))
    }

    /// a packet of the switch's own
    fn send_own(&mut self, port: Option<u32>, fields: Fields<S::Shim>, headers: HeadersOf<H, S>) {
        let mut packet = Descriptor {
            headers: self.out.headers().put(headers),
            fields,
        };
        match port.or_else(|| self.route(&mut packet)) {
            Some(port) => {
                let from = std::mem::replace(&mut self.from, NOWHERE);
                self.enqueue(port, packet, u64::MAX);
                self.from = from;
            }
            None => self.unroutable(packet),
        }
    }

    /// one that is not of a transport
    fn send_control(
        &mut self,
        to: Destination,
        (class, bytes): (u8, u32),
        headers: HeadersOf<H, S>,
    ) {
        let own = self.own();
        let (port, dst) = match to {
            Destination::Port(port) => (Some(port), Address::LINK),
            Destination::Device(device) => {
                let dst = self.hardware.attachment(device);
                let number = self.hardware.number;
                let dst = dst.unwrap_or_else(|| panic!("switch {number} has no way to {device:?}"));
                (None, dst)
            }
        };
        let fields = Fields::of_message((dst, own), (class, bytes));
        self.send_own(port, fields.with_shim(S::Shim::default()), headers);
    }
}

impl<H, S: Program<H>, E: Execution<H, S>> Asic<H, S> for AsicContext<'_, H, S, E> {
    #[inline(always)]
    fn now(&self) -> Time {
        self.now
    }

    #[inline(always)]
    fn switch(&self) -> SwitchId {
        SwitchId(self.hardware.number)
    }

    #[inline(always)]
    fn next_hops(&self, dst: Address) -> &[u32] {
        let hardware = &self.hardware;
        if dst.switch().0 != hardware.number {
            return hardware.routes.next_hops(dst.switch());
        }
        let port = dst.port() as usize;
        hardware.local_ports.get(port..=port).unwrap_or(&[])
    }

    fn routes(&self) -> &Routes {
        &self.hardware.routes
    }

    fn set_routes(&mut self, routes: Routes) {
        assert!(
            routes.switch() == self.switch()
                && routes.switches() == self.hardware.routes.switches(),
            "routes that are not those of this switch"
        );
        self.hardware.routes = routes;
    }

    #[inline(always)]
    fn ports(&self) -> u32 {
        self.hardware.ports.len() as u32
    }

    #[inline(always)]
    fn port(&mut self, port: u32) -> &Port<S::Shim> {
        self.out.catch_up(self.hardware, port);
        &self.hardware.ports[port as usize]
    }

    #[inline(always)]
    fn registers(&mut self, port: u32) -> &S::Registers {
        self.out.catch_up(self.hardware, port);
        &self.hardware.registers[port as usize]
    }

    #[inline(always)]
    fn header(&mut self, packet: &Descriptor<S::Shim>) -> Option<&mut H> {
        self.out.headers().get_mut(packet.headers).transport()
    }

    #[inline(always)]
    fn forward(&mut self, mut packet: Descriptor<S::Shim>) {
        match self.route(&mut packet) {
            Some(port) => self.send(port, packet),
            None => self.unroutable(packet),
        }
    }

    #[inline(always)]
    fn route(&mut self, packet: &mut Descriptor<S::Shim>) -> Option<u32> {
        let ends = (packet.src(), packet.dst());
        (self.hardware).route(self.from.0, ends, packet.entropy_mut())
    }

    fn consume(&mut self, packet: Descriptor<S::Shim>) {
        self.out.free(packet.headers);
    }

    fn unroutable(&mut self, packet: Descriptor<S::Shim>) {
        self.out.free(packet.headers);
        (self.out).lost(self.now, || Loss::Unroutable { dst: packet.dst() });
    }

    fn drop(&mut self, packet: Descriptor<S::Shim>) {
        self.out.free(packet.headers);
        self.out.lost(self.now, || Loss::Dropped {
            dst: packet.dst(),
            src: packet.src(),
            bytes: packet.bytes(),
        });
    }

    #[inline(always)]
    fn send(&mut self, port: u32, packet: Descriptor<S::Shim>) {
        if let Some(packet) = self.out.defer(self.hardware, port, packet) {
            self.enqueue(port, packet, u64::MAX);
        }
    }

    #[inline(always)]
    fn enqueue(&mut self, port: u32, packet: Descriptor<S::Shim>, threshold: u64) -> Admission {
        self.out.prepare(self.hardware, port);
        let way = (self.from, port, threshold);
        self.hardware.enqueue(self.now, way, packet, self.out)
    }

    fn replicate(&mut self, packet: &Descriptor<S::Shim>) -> Descriptor<S::Shim>
    where
        H: Clone,
    {
        let store = self.out.headers();
        let headers = store.get_mut(packet.headers).clone();
        Descriptor {
            fields: packet.fields,
            headers: store.put(headers),
        }
    }

    fn pause_upstream(&mut self, port: u32, class: u8) {
        self.out.catch_up(self.hardware, port);
        (self.hardware).pause_by_program(self.now, (port, class), true, self.out);
    }

    fn resume_upstream(&mut self, port: u32, class: u8) {
        self.out.catch_up(self.hardware, port);
        (self.hardware).pause_by_program(self.now, (port, class), false, self.out);
    }

    fn pause_queue(&mut self, port: u32, class: u8) {
        self.hold_queue(port, class, true);
    }

    fn resume_queue(&mut self, port: u32, class: u8) {
        self.hold_queue(port, class, false);
    }

    fn free_buffer(&mut self) -> Option<u64> {
        self.out.join(self.hardware);
        Some(self.hardware.buffer.as_ref()?.free())
    }

    fn originate(&mut self, packet: Packet<H>) {
        let (fields, header) = packet.split();
        let fields = fields.with_shim(S::Shim::default());
        self.send_own(None, fields, Headers::Transport(header));
    }

    fn send_message(
        &mut self,
        to: impl Into<Destination>,
        class: u8,
        bytes: u32,
        message: S::Message,
    ) {
        self.send_control(to.into(), (class, bytes), Headers::Message(message));
    }

    fn connect(&mut self, ocs: impl Into<Destination>, connections: Connections) {
        let ocs = ocs.into();
        let there = match ocs {
            Destination::Port(port) => Some(port),
            Destination::Device(device) => (self.hardware.attachment(device))
                .filter(|at| at.switch().0 == self.hardware.number)
                .map(Address::port),
        };
        let Some(port) = there else {
            let bytes = CONTROL + 8 * connections.len() as u32;
            return self.send_control(ocs, (0, bytes), Headers::Connect(connections));
        };
        self.out.catch_up(self.hardware, port);
        let port = &mut self.hardware.ports[port as usize];
        if port.is_up(self.now) {
            let command = Control::Connect(connections.len() as u32);
            let connections = self.out.headers().put(Headers::Connect(connections));
            port.control(self.now, command, Some(connections), self.out);
        }
    }

    fn notify_idle(&mut self, port: u32) {
        assert!(
            S::EVENTS.has_port_idle(),
            "a program that waits for `port_idle` says so in its `EVENTS`"
        );
        self.out.catch_up(self.hardware, port);
        self.hardware.notify[port as usize] = true;
        self.hardware.ports[port as usize].call_back(self.now, self.out);
    }

    fn timer(&mut self, delay: Duration, timer: S::Timer) {
        self.out.timer(delay, Timer::Program(timer));
    }

    fn random(&mut self) -> &mut Random {
        &mut self.hardware.random
    }

    fn record(&mut self, record: impl Fn() -> S::Record) {
        self.out.record(record);
    }
}
