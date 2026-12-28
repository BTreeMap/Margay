//! forwards a packet toward the switch its destination attaches to.
//! simplified: switch latency is part of the delay of the links into it, so a packet
//! is enqueued the instant it arrives here

use super::buffer::Shared;
use super::cbfc::{CreditCounts, CreditUpdate, Credits};
use super::packet::{Address, Connections, Frame, Headers, Packet};
use super::port::{Admission, Outage, Port};
use super::program::{Asic, HeadersOf, Hop, PacketOf, Program};
use super::random::Random;
use super::routes::Routes;
use super::{Loss, NO_PORT, Wire};
use crate::kernel::{Duration, OutEdge, Time};

/// a switch and the program it runs
#[derive(Clone)]
pub struct Switch<H, S: Program<H> = ()> {
    program: S,
    chassis: Chassis<H, S>,
}

#[derive(Clone)]
struct Chassis<H, S: Program<H>> {
    number: u32,
    ports: Vec<Port<HeadersOf<H, S>>>,
    egress: Vec<S::Egress>,
    routes: Routes,
    /// ports of this switch by number, for a packet whose destination attaches here
    here: Vec<u32>,
    buffer: Option<Box<Shared>>,
    credits: Option<Box<Credits>>,
    /// per port: the program asked for `port_idle`
    notify: Vec<bool>,
    /// port and class of packets that have left their queues, for `Program::departed`
    departed: Vec<(u32, u8)>,
    /// per port, bit `c`: the program has paused class `c` at the far end. empty until it does
    paused: Vec<u32>,
    random: Random,
}

/// what a switch needs of the node it is part of
pub(super) trait Out<H, S: Program<H>>: Wire<HeadersOf<H, S>> {
    fn program_timer(&mut self, delay: Duration, timer: S::Timer);
    fn program_record(&mut self, record: impl Fn() -> S::Record);
}

/// what a switch is made of, with its number
pub(super) struct Made<H, S: Program<H>> {
    pub number: u32,
    pub ports: Vec<Port<HeadersOf<H, S>>>,
    pub routes: Routes,
    pub buffer: Option<Box<Shared>>,
    pub credits: Option<Box<Credits>>,
    pub random: Random,
}

/// the switch below its program, for one call
struct Below<'a, H, S: Program<H>, O> {
    now: Time,
    /// the port and class the packet being handled came in with
    from: (u32, u8),
    chassis: &'a mut Chassis<H, S>,
    out: &'a mut O,
}

/// what a port of a switch needs: the outbox, and the program for a packet that departs
struct Egress<'a, H, S: Program<H>, O> {
    state: &'a mut [S::Egress],
    departed: &'a mut Vec<(u32, u8)>,
    out: &'a mut O,
}

impl<H: Clone, S: Program<H>> Switch<H, S> {
    pub(super) fn new(program: S, made: Made<H, S>) -> Switch<H, S> {
        let Made {
            number,
            ports,
            routes,
            buffer,
            credits,
            random,
        } = made;
        assert!(
            Port::are_numbered(ports.iter()),
            "port n of a switch has number n"
        );
        let egress = |port| program.egress(number, port);
        let egress = (0..ports.len() as u32).map(egress).collect();
        Switch {
            program,
            chassis: Chassis {
                number,
                egress,
                here: (0..ports.len() as u32).collect(),
                notify: vec![false; ports.len()],
                departed: Vec::new(),
                paused: Vec::new(),
                ports,
                routes,
                buffer,
                credits,
                random,
            },
        }
    }

    pub fn ports(&self) -> &[Port<HeadersOf<H, S>>] {
        &self.chassis.ports
    }

    pub fn program(&self) -> &S {
        &self.program
    }

    /// credits that `port` has used at the far end of its link, for packets of `class`. none
    /// if that class has no credits
    pub fn credits_used(&self, port: u32, class: u8) -> Option<u32> {
        self.chassis.credits.as_ref()?.used(port, class)
    }

    /// most bytes its shared buffer has held. none if it has none
    pub fn buffer_peak(&self) -> Option<u64> {
        self.chassis.buffer.as_ref().map(|shared| shared.peak())
    }
}

impl<H, S: Program<H>> Switch<H, S> {
    fn parts<'a, O>(
        &'a mut self,
        now: Time,
        from: (u32, u8),
        out: &'a mut O,
    ) -> (&'a mut S, Below<'a, H, S, O>) {
        let chassis = &mut self.chassis;
        let below = Below {
            now,
            from,
            chassis,
            out,
        };
        (&mut self.program, below)
    }

    #[inline(always)]
    pub(super) fn receive(
        &mut self,
        now: Time,
        from: u32,
        frame: Frame<HeadersOf<H, S>>,
        out: &mut impl Out<H, S>,
    ) {
        let packet = match frame {
            Frame::Packet(packet) => packet,
            Frame::Pause { class, paused } => {
                self.chassis.pause(now, from, (class, paused), out);
                return self.departed(now, out);
            }
            Frame::LossOfSignal { until, packets } => {
                return self.link_down(now, from, Outage::Disabled { until, packets }, out);
            }
            Frame::Credits(update, counts) => {
                return self.credits(now, from, (update, counts), out);
            }
            Frame::Connect(_) => return,
        };
        let credits = self.chassis.credits.is_some();
        if credits {
            self.chassis.arrives(from, &packet);
        }
        let (program, mut asic) = self.parts(now, (from, packet.class), out);
        if let Headers::Transport { .. } = packet.header {
            program.packet(from, packet, &mut asic);
        } else if let Headers::Message(message) = packet.header {
            asic.from = NOWHERE;
            program.message(from, message, &mut asic);
        }
        if credits {
            self.chassis.passed(now, out);
        }
        self.departed(now, out);
    }

    fn credits(
        &mut self,
        now: Time,
        from: u32,
        (update, counts): (CreditUpdate, CreditCounts),
        out: &mut impl Out<H, S>,
    ) {
        match update {
            CreditUpdate::Consumed => self.chassis.synchronized(now, from, counts, out),
            CreditUpdate::Freed => {
                // the edges for control ordered sets come after those for packets
                let port = from - self.chassis.ports.len() as u32;
                let freed = self.chassis.returned(now, port, counts, out);
                self.freed(now, port, freed, out);
                self.departed(now, out);
            }
        }
    }

    pub(super) fn credit_update(
        &mut self,
        now: Time,
        port: u32,
        update: CreditUpdate,
        out: &mut impl Out<H, S>,
    ) {
        self.chassis.due(now, port, update, out);
    }

    pub(super) fn tx_done(&mut self, now: Time, port: u32, out: &mut impl Out<H, S>) {
        let freed = self.chassis.tx_done(now, port, out);
        self.freed(now, port, freed, out);
        self.departed(now, out);
    }

    pub(super) fn timer(&mut self, now: Time, timer: S::Timer, out: &mut impl Out<H, S>) {
        let (program, mut asic) = self.parts(now, NOWHERE, out);
        program.timer(timer, &mut asic);
        self.departed(now, out);
    }

    pub(super) fn input(&mut self, now: Time, input: S::Input, out: &mut impl Out<H, S>) {
        let (program, mut asic) = self.parts(now, NOWHERE, out);
        program.input(input, &mut asic);
        self.departed(now, out);
    }

    pub(super) fn link_down(
        &mut self,
        now: Time,
        port: u32,
        outage: Outage,
        out: &mut impl Out<H, S>,
    ) {
        if port as usize >= self.chassis.ports.len() {
            return;
        }
        let freed = self.chassis.link_down(now, port, outage, out);
        self.freed(now, port, freed || outage.drops(now), out);
        let (program, mut asic) = self.parts(now, NOWHERE, out);
        program.link_changed(port, &mut asic);
        self.departed(now, out);
    }

    /// the program hears of what has left, and of what leaves as it does so
    #[inline(always)]
    fn departed(&mut self, now: Time, out: &mut impl Out<H, S>) {
        if !S::DEPARTURES {
            return;
        }
        let mut next = 0;
        while let Some(&(port, class)) = self.chassis.departed.get(next) {
            next += 1;
            let (program, mut asic) = self.parts(now, NOWHERE, out);
            program.departed(port, class, &mut asic);
        }
        self.chassis.departed.clear();
    }

    #[inline(always)]
    fn freed(&mut self, now: Time, port: u32, freed: bool, out: &mut impl Out<H, S>) {
        let at = port as usize;
        if !freed || !self.chassis.notify[at] || self.chassis.ports[at].queue_length() > 0 {
            return;
        }
        // the last packet may have started just now
        if !self.chassis.ports[at].arm(now, out) {
            self.chassis.notify[at] = false;
            let (program, mut asic) = self.parts(now, NOWHERE, out);
            program.port_idle(port, &mut asic);
        }
    }
}

const NOWHERE: (u32, u8) = (NO_PORT, 0);

impl<H, S: Program<H>> Chassis<H, S> {
    /// queues at port `to` a packet that came in at `from`, if its queue then holds
    /// `threshold` bytes at most
    #[inline(always)]
    fn enqueue(
        &mut self,
        now: Time,
        (from, to, threshold): ((u32, u8), u32, u64),
        packet: Packet<HeadersOf<H, S>>,
        out: &mut impl Wire<HeadersOf<H, S>>,
    ) -> Admission {
        let port = &mut self.ports[to as usize];
        let wire = &mut Egress::<H, S, _> {
            state: &mut self.egress,
            departed: &mut self.departed,
            out,
        };
        let (class, bytes) = (packet.class, packet.bytes);
        // not of the class that a trimmed packet is queued in
        let within = |of| if of == class { threshold } else { u64::MAX };
        let Some(shared) = &mut self.buffer else {
            return port.admit(now, packet, |class, _| within(class), wire);
        };
        let before = port.queue_length();
        let limit = |class, held| shared.limit(class, held).min(within(class));
        let admission = match &mut self.credits {
            None => port.admit(now, packet, limit, wire),
            Some(credits) => credits.admit(now, to, port, packet, limit, wire),
        };
        let after = port.queue_length();
        shared.changed(class, before, after);
        if admission == Admission::Accepted
            && after > before
            && shared.stored(from, (to, class), bytes)
        {
            self.pause_by_pfc(now, from, true, out);
        }
        admission
    }

    /// PFC pauses a class at the far end of a port, or lets it go on. the program may have
    /// paused it too: the far end hears of the first pause to begin and of the last to end
    #[cold]
    fn pause_by_pfc(
        &mut self,
        now: Time,
        (port, class): (u32, u8),
        paused: bool,
        out: &mut impl Wire<HeadersOf<H, S>>,
    ) {
        let programs = self.paused.get(port as usize).copied().unwrap_or(0);
        if programs >> class & 1 == 0 {
            self.ports[port as usize].control(now, Frame::Pause { class, paused }, out);
        }
    }

    /// the same for the program
    #[cold]
    fn pause_by_program(
        &mut self,
        now: Time,
        (port, class): (u32, u8),
        paused: bool,
        out: &mut impl Wire<HeadersOf<H, S>>,
    ) {
        self.paused.resize(self.ports.len(), 0);
        let programs = &mut self.paused[port as usize];
        *programs = *programs & !(1 << class) | u32::from(paused) << class;
        let shared = self.buffer.as_ref();
        if !shared.is_some_and(|shared| shared.pauses(port, class)) {
            self.ports[port as usize].control(now, Frame::Pause { class, paused }, out);
        }
    }

    #[inline(always)]
    fn tx_done(&mut self, now: Time, port: u32, out: &mut impl Wire<HeadersOf<H, S>>) -> bool {
        self.dequeue(now, port, out, |port, wire| port.tx_done(now, wire))
    }

    fn pause(
        &mut self,
        now: Time,
        port: u32,
        (class, paused): (u8, bool),
        out: &mut impl Wire<HeadersOf<H, S>>,
    ) {
        self.dequeue(now, port, out, |port, wire| {
            port.pause(now, class, paused, wire)
        });
        if self.notify[port as usize] {
            self.ports[port as usize].arm(now, out);
        }
    }

    /// `next` may send one packet of `port`: what it held of the shared buffer is free
    #[inline(always)]
    fn dequeue<O: Wire<HeadersOf<H, S>>, R>(
        &mut self,
        now: Time,
        port: u32,
        out: &mut O,
        next: impl FnOnce(&mut Port<HeadersOf<H, S>>, &mut Egress<H, S, O>) -> R,
    ) -> R {
        let at = &mut self.ports[port as usize];
        let wire = &mut Egress::<H, S, _> {
            state: &mut self.egress,
            departed: &mut self.departed,
            out,
        };
        let Some(shared) = &mut self.buffer else {
            return next(at, wire);
        };
        let before = at.queue_length();
        let done = next(at, wire);
        let after = at.queue_length();
        if after < before {
            let (class, _) = at.last_sent();
            shared.changed(class, before, after);
            if let Some(credits) = &mut self.credits
                && let Some(freed) = credits.dequeued(now, port, at, wire)
                && let Some(from) = self.ports.get_mut(freed.0 as usize)
            {
                credits.free(now, freed, from, wire);
            }
            if let Some(from) = shared.released(port, class) {
                self.pause_by_pfc(now, from, false, out);
            }
        }
        done
    }

    /// `packet` has come in at port `from`
    fn arrives(&mut self, from: u32, packet: &Packet<HeadersOf<H, S>>) {
        if let Some(credits) = &mut self.credits {
            credits.arrives(from, packet.class, packet.bytes);
        }
    }

    /// that packet is handled: unless it is queued it has left the buffer
    fn passed(&mut self, now: Time, out: &mut impl Wire<HeadersOf<H, S>>) {
        if let Some(credits) = &mut self.credits
            && let Some(freed) = credits.passed()
        {
            credits.free(now, freed, &mut self.ports[freed.0 as usize], out);
        }
    }

    /// a CF_Update has come to `port`. whether the port may send
    fn returned(
        &mut self,
        now: Time,
        port: u32,
        counts: CreditCounts,
        out: &mut impl Wire<HeadersOf<H, S>>,
    ) -> bool {
        if let Some(credits) = &mut self.credits {
            credits.returned(port, &mut self.ports[port as usize], counts);
        }
        self.dequeue(now, port, out, |port, wire| port.resume(now, wire))
    }

    /// a CC_Update has come in at port `from`
    fn synchronized(
        &mut self,
        now: Time,
        from: u32,
        counts: CreditCounts,
        out: &mut impl Wire<HeadersOf<H, S>>,
    ) {
        if let Some(credits) = &mut self.credits {
            credits.synchronized(now, from, &mut self.ports[from as usize], counts, out);
        }
    }

    fn due(
        &mut self,
        now: Time,
        port: u32,
        update: CreditUpdate,
        out: &mut impl Wire<HeadersOf<H, S>>,
    ) {
        if let Some(credits) = &mut self.credits {
            credits.due(now, port, update, &mut self.ports[port as usize], out);
        }
    }

    fn link_down(
        &mut self,
        now: Time,
        port: u32,
        outage: Outage,
        out: &mut impl Wire<HeadersOf<H, S>>,
    ) -> bool {
        if !outage.drops(now) {
            return self.dequeue(now, port, out, |port, wire| {
                port.link_down(now, outage, wire)
            });
        }
        let at = &mut self.ports[port as usize];
        if let Some(shared) = &mut self.buffer {
            for class in 0..at.classes() as u8 {
                shared.changed(class, at.class_queue_length(class), 0);
            }
        }
        if S::DEPARTURES {
            for class in 0..at.classes() as u8 {
                let lost = std::iter::repeat_n((port, class), at.packets(class));
                self.departed.extend(lost);
            }
        }
        let wire = &mut Egress::<H, S, _> {
            state: &mut self.egress,
            departed: &mut self.departed,
            out,
        };
        let freed = at.link_down(now, outage, wire);
        if let Some(credits) = &mut self.credits {
            while let Some(freed) = credits.emptied(port) {
                if let Some(from) = self.ports.get_mut(freed.0 as usize) {
                    credits.free(now, freed, from, wire);
                }
            }
        }
        if let Some(shared) = &mut self.buffer {
            let lifted: Vec<_> = std::iter::from_fn(|| shared.emptied(port)).collect();
            for from in lifted {
                self.pause_by_pfc(now, from, false, out);
            }
        }
        freed
    }
}

impl<H, S: Program<H>, O: Wire<HeadersOf<H, S>>> Wire<HeadersOf<H, S>> for Egress<'_, H, S, O> {
    #[inline(always)]
    fn send(&mut self, edge: OutEdge, delay: Duration, frame: Frame<HeadersOf<H, S>>) {
        self.out.send(edge, delay, frame);
    }

    #[inline(always)]
    fn tx_done(&mut self, delay: Duration, port: u32) {
        self.out.tx_done(delay, port);
    }

    fn credit_update(&mut self, delay: Duration, port: u32, update: CreditUpdate) {
        self.out.credit_update(delay, port, update);
    }

    #[inline(always)]
    fn lost(&mut self, loss: impl Fn() -> Loss) {
        self.out.lost(loss);
    }

    #[inline(always)]
    fn departs(
        &mut self,
        hop: impl FnOnce(&Packet<HeadersOf<H, S>>) -> Hop,
        packet: &mut Packet<HeadersOf<H, S>>,
    ) {
        let hop = hop(packet);
        if S::DEPARTURES {
            self.departed.push((hop.port, hop.class));
        }
        if let Some((header, shim)) = packet.header.transport() {
            S::departs(&mut self.state[hop.port as usize], &hop, header, shim);
        }
    }
}

impl<H, S: Program<H>, O: Out<H, S>> Asic<H, S> for Below<'_, H, S, O> {
    fn now(&self) -> Time {
        self.now
    }

    fn switch(&self) -> u32 {
        self.chassis.number
    }

    fn next_hops(&self, dst: Address) -> &[u32] {
        let chassis = &self.chassis;
        if dst.switch != chassis.number {
            return chassis.routes.next_hops(dst.switch);
        }
        let port = dst.port as usize;
        chassis.here.get(port..=port).unwrap_or(&[])
    }

    fn ports(&self) -> &[Port<HeadersOf<H, S>>] {
        &self.chassis.ports
    }

    fn egress(&self, port: u32) -> &S::Egress {
        &self.chassis.egress[port as usize]
    }

    #[inline(always)]
    fn forward(&mut self, mut packet: PacketOf<H, S>) {
        match self.route(&mut packet) {
            Some(port) => {
                self.send(port, packet);
            }
            None => self.unroutable(packet),
        }
    }

    #[inline(always)]
    fn route(&mut self, packet: &mut PacketOf<H, S>) -> Option<u32> {
        let toward = self.chassis.routes.toward(packet);
        toward.filter(|port| (*port as usize) < self.chassis.ports.len())
    }

    fn unroutable(&mut self, packet: PacketOf<H, S>) {
        self.out.lost(|| Loss::Unroutable { dst: packet.dst });
    }

    fn drop(&mut self, packet: PacketOf<H, S>) {
        self.out.lost(|| Loss::Dropped {
            dst: packet.dst,
            src: packet.src,
            bytes: packet.bytes,
        });
    }

    #[inline(always)]
    fn send(&mut self, port: u32, packet: PacketOf<H, S>) -> Admission {
        self.send_within(port, packet, u64::MAX)
    }

    #[inline(always)]
    fn send_within(&mut self, port: u32, packet: PacketOf<H, S>, threshold: u64) -> Admission {
        let way = (self.from, port, threshold);
        (self.chassis).enqueue(self.now, way, packet, self.out)
    }

    fn pause(&mut self, port: u32, class: u8, paused: bool) {
        (self.chassis).pause_by_program(self.now, (port, class), paused, self.out);
    }

    fn free_buffer(&self) -> Option<u64> {
        Some(self.chassis.buffer.as_ref()?.free())
    }

    fn originate(&mut self, packet: Packet<H>) {
        let mut packet = packet.seal(S::Shim::default());
        match self.route(&mut packet) {
            Some(port) => {
                let way = (NOWHERE, port, u64::MAX);
                (self.chassis).enqueue(self.now, way, packet, self.out);
            }
            None => self.unroutable(packet),
        }
    }

    fn send_message(&mut self, port: u32, class: u8, bytes: u32, message: S::Message) {
        let here = Address {
            switch: self.chassis.number,
            port,
        };
        let packet = Packet {
            class,
            ..Packet::new(here, here, bytes, Headers::Message(message))
        };
        (self.chassis).enqueue(self.now, (NOWHERE, port, u64::MAX), packet, self.out);
    }

    fn connect(&mut self, port: u32, connections: Connections) {
        let port = &mut self.chassis.ports[port as usize];
        if port.is_up(self.now) {
            port.control(self.now, Frame::Connect(connections), self.out);
        }
    }

    fn notify_idle(&mut self, port: u32) {
        let chassis = &mut self.chassis;
        chassis.notify[port as usize] = true;
        chassis.ports[port as usize].arm(self.now, self.out);
    }

    fn timer(&mut self, delay: Duration, timer: S::Timer) {
        self.out.program_timer(delay, timer);
    }

    fn random(&mut self) -> &mut Random {
        &mut self.chassis.random
    }

    fn record(&mut self, record: impl Fn() -> S::Record) {
        self.out.program_record(record);
    }
}
