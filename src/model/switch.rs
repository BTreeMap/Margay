//! forwards a packet toward the switch its destination attaches to.
//! simplified: switch latency is part of the delay of the links into it, so a packet
//! is enqueued the instant it arrives here

use super::buffer::Shared;
use super::packet::{Address, Ecn, Frame, Packet, Payload, Trimming};
use super::port::{Admission, Port, WhileDown};
use super::program::{Asic, Hop, PacketOf, PayloadOf, Program};
use super::random::Random;
use super::{Fault, Wire};
use crate::kernel::{Duration, Outgoing, Time};
use crate::rapid;

/// a switch and the program it runs
#[derive(Clone)]
pub struct Switch<H, S: Program<H> = ()> {
    program: S,
    chassis: Chassis<H, S>,
}

#[derive(Clone)]
struct Chassis<H, S: Program<H>> {
    number: u32,
    ports: Vec<Port<PayloadOf<H, S>>>,
    egress: Vec<S::Egress>,
    /// per switch a packet may be for: which of `next_hops` leads there
    route: Vec<u32>,
    next_hops: Vec<NextHops>,
    /// ports of this switch by number, for a packet whose destination attaches here
    here: Vec<u32>,
    salt: u64,
    multipath: Multipath,
    buffer: Option<Box<Shared>>,
    /// per port: the program asked for `port_idle`
    notify: Vec<bool>,
    random: Random,
}

/// what a switch needs of the node it is part of
pub(super) trait Out<H, S: Program<H>>: Wire<PayloadOf<H, S>> {
    fn program_timer(&mut self, delay: Duration, timer: S::Timer);
    fn program_record(&mut self, record: impl Fn() -> S::Record);
}

/// the ports on the shortest paths to some switch
#[derive(Clone, PartialEq, Eq, PartialOrd, Ord, Debug)]
pub struct NextHops {
    ports: Vec<u32>,
    /// `through[i]`: shortest paths by way of the first `i + 1` ports. empty where every
    /// port leads to as many, as in a Clos
    through: Vec<u32>,
}

/// how a switch picks one of its equal-cost next hops
#[derive(Clone, Copy, PartialEq, Eq, Default, Debug)]
pub enum Multipath {
    /// hash of both addresses and the entropy value, salted per switch. a flow that keeps
    /// its entropy keeps its path, and a new entropy for each packet sprays
    #[default]
    Ecmp,
    /// the entropy value is the number of the path: `0..Directory::paths` name each
    /// shortest path once, and higher ones start over. a switch takes the part that picks
    /// its next hop and passes on the rest: with `n` next hops that lead to equally many
    /// paths, `entropy % n` and `entropy / n`
    SourceRouting,
}

impl NextHops {
    /// ports, each with the number of shortest paths from the switch it leads to
    pub fn new(ports: impl Iterator<Item = (u32, u32)>) -> NextHops {
        let (ports, paths): (Vec<u32>, Vec<u32>) = ports.unzip();
        let through = match paths.windows(2).all(|pair| pair[0] == pair[1]) {
            true => Vec::new(),
            false => (paths.iter())
                .scan(0u32, |sum, paths| {
                    *sum = sum.saturating_add(*paths);
                    Some(*sum)
                })
                .collect(),
        };
        NextHops { ports, through }
    }

    /// index of the port that path `path` takes. `path` becomes its number from there on
    #[inline]
    fn follow(&self, path: &mut u32) -> usize {
        let Some(all) = self.through.last() else {
            let count = self.ports.len() as u32;
            let pick = *path % count;
            *path /= count;
            return pick as usize;
        };
        *path %= all;
        let pick = self.through.partition_point(|through| through <= path);
        *path -= pick.checked_sub(1).map_or(0, |before| self.through[before]);
        pick
    }
}

/// what a switch is made of, with its number
pub(super) struct Made<H, S: Program<H>> {
    pub number: u32,
    pub ports: Vec<Port<PayloadOf<H, S>>>,
    /// `next_hops[route[s]]`: the ports toward switch `s`
    pub route: Vec<u32>,
    pub next_hops: Vec<NextHops>,
    pub multipath: Multipath,
    pub salt: u64,
    pub buffer: Option<Box<Shared>>,
    pub random: Random,
}

/// the switch below its program, for one call
struct Below<'a, H, S: Program<H>, O> {
    now: Time,
    /// the port the packet or message being handled came in at
    from: u32,
    chassis: &'a mut Chassis<H, S>,
    out: &'a mut O,
}

/// what a port of a switch needs: the outbox, and the program for a packet that departs
struct Egress<'a, H, S: Program<H>, O> {
    state: &'a mut [S::Egress],
    out: &'a mut O,
}

impl<H: Clone, S: Program<H>> Switch<H, S> {
    pub(super) fn new(program: S, made: Made<H, S>) -> Switch<H, S> {
        let Made {
            number,
            ports,
            route,
            next_hops,
            multipath,
            salt,
            buffer,
            random,
        } = made;
        assert!(
            Port::are_numbered(ports.iter()),
            "port n of a switch has number n"
        );
        Switch {
            program,
            chassis: Chassis {
                number,
                egress: vec![S::Egress::default(); ports.len()],
                here: (0..ports.len() as u32).collect(),
                notify: vec![false; ports.len()],
                ports,
                route,
                next_hops,
                salt,
                multipath,
                buffer,
                random,
            },
        }
    }

    pub fn ports(&self) -> &[Port<PayloadOf<H, S>>] {
        &self.chassis.ports
    }

    pub fn program(&self) -> &S {
        &self.program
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
        from: u32,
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
        frame: Frame<PayloadOf<H, S>>,
        out: &mut impl Out<H, S>,
    ) {
        let packet = match frame {
            Frame::Packet(packet) => packet,
            Frame::Pause { class, paused } => {
                return self.chassis.pause(now, from, (class, paused), out);
            }
        };
        let (program, mut asic) = self.parts(now, from, out);
        if let Payload::Transport(_) = packet.header {
            program.packet(from, packet, &mut asic);
        } else if let Payload::Message(message) = packet.header {
            asic.from = NONE;
            program.message(from, message, &mut asic);
        }
    }

    pub(super) fn tx_done(&mut self, now: Time, port: u32, out: &mut impl Out<H, S>) {
        let freed = self.chassis.tx_done(now, port, out);
        self.freed(now, port, freed, out);
    }

    pub(super) fn timer(&mut self, now: Time, timer: S::Timer, out: &mut impl Out<H, S>) {
        let (program, mut asic) = self.parts(now, NONE, out);
        program.timer(timer, &mut asic);
    }

    pub(super) fn input(&mut self, now: Time, input: S::Input, out: &mut impl Out<H, S>) {
        let (program, mut asic) = self.parts(now, NONE, out);
        program.input(input, &mut asic);
    }

    pub(super) fn link_down(
        &mut self,
        now: Time,
        port: u32,
        down: (Time, WhileDown),
        out: &mut impl Out<H, S>,
    ) {
        if port as usize >= self.chassis.ports.len() {
            return;
        }
        let freed = self.chassis.link_down(now, port, down, out);
        self.freed(now, port, freed, out);
        let (program, mut asic) = self.parts(now, NONE, out);
        program.link_changed(port, &mut asic);
    }

    #[inline(always)]
    fn freed(&mut self, now: Time, port: u32, freed: bool, out: &mut impl Out<H, S>) {
        let at = port as usize;
        if freed && self.chassis.notify[at] && self.chassis.ports[at].queue_length() == 0 {
            self.chassis.notify[at] = false;
            let (program, mut asic) = self.parts(now, NONE, out);
            program.port_idle(port, &mut asic);
        }
    }
}

/// no ingress port: a packet that a program made, or held back
const NONE: u32 = u32::MAX;

impl<H, S: Program<H>> Chassis<H, S> {
    fn next_hops(&self, to: u32) -> Option<&NextHops> {
        self.next_hops.get(*self.route.get(to as usize)? as usize)
    }

    fn toward<C>(&self, packet: &mut Packet<C>) -> Option<u32> {
        if packet.dst.switch == self.number {
            return Some(packet.dst.port);
        }
        let next_hops = self.next_hops(packet.dst.switch)?;
        let ports = &next_hops.ports;
        let count = u32::try_from(ports.len()).ok().filter(|count| *count > 0)?;
        let pick = match self.multipath {
            Multipath::Ecmp => {
                let address = |host: Address| u64::from(host.switch) << 32 | u64::from(host.port);
                let flow = [
                    address(packet.src),
                    address(packet.dst),
                    packet.entropy.into(),
                ];
                let hash = rapid::hash(&flow, self.salt);
                ((u128::from(hash) * u128::from(count)) >> 64) as usize
            }
            Multipath::SourceRouting => next_hops.follow(&mut packet.entropy),
        };
        ports.get(pick).copied()
    }

    /// queues at port `to` a packet that came in at port `from`
    #[inline(always)]
    fn enqueue(
        &mut self,
        now: Time,
        (from, to): (u32, u32),
        packet: Packet<PayloadOf<H, S>>,
        out: &mut impl Wire<PayloadOf<H, S>>,
    ) {
        let port = &mut self.ports[to as usize];
        let wire = &mut Egress::<H, S, _> {
            state: &mut self.egress,
            out,
        };
        let Some(shared) = &mut self.buffer else {
            port.enqueue(now, packet, wire);
            return;
        };
        let (class, bytes, before) = (packet.class, packet.bytes, port.queue_length());
        let limit = |class, held| shared.limit(class, held);
        let admission = port.admit(now, packet, limit, wire);
        let after = port.queue_length();
        shared.changed(before, after);
        if admission == Admission::Accepted
            && after > before
            && let Some(pause) = shared.stored((from, to), class, bytes)
        {
            self.ports[from as usize].control(now, pause, wire);
        }
    }

    #[inline(always)]
    fn tx_done(&mut self, now: Time, port: u32, out: &mut impl Wire<PayloadOf<H, S>>) -> bool {
        self.dequeue(now, port, out, |port, wire| port.tx_done(now, wire))
    }

    fn pause(
        &mut self,
        now: Time,
        port: u32,
        (class, paused): (u8, bool),
        out: &mut impl Wire<PayloadOf<H, S>>,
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
    fn dequeue<O: Wire<PayloadOf<H, S>>, R>(
        &mut self,
        now: Time,
        port: u32,
        out: &mut O,
        next: impl FnOnce(&mut Port<PayloadOf<H, S>>, &mut Egress<H, S, O>) -> R,
    ) -> R {
        let at = &mut self.ports[port as usize];
        let wire = &mut Egress::<H, S, _> {
            state: &mut self.egress,
            out,
        };
        let Some(shared) = &mut self.buffer else {
            return next(at, wire);
        };
        let before = at.queue_length();
        let done = next(at, wire);
        let after = at.queue_length();
        if after < before {
            shared.changed(before, after);
            if let Some((from, resume)) = shared.released(port, at.sent_class()) {
                self.ports[from as usize].control(now, resume, wire);
            }
        }
        done
    }

    fn link_down(
        &mut self,
        now: Time,
        port: u32,
        down: (Time, WhileDown),
        out: &mut impl Wire<PayloadOf<H, S>>,
    ) -> bool {
        let (until, packets) = down;
        if until <= now || packets == WhileDown::Hold {
            return self.dequeue(now, port, out, |port, wire| port.link_down(now, down, wire));
        }
        let at = &mut self.ports[port as usize];
        let wire = &mut Egress::<H, S, _> {
            state: &mut self.egress,
            out,
        };
        let before = at.queue_length();
        let freed = at.link_down(now, down, wire);
        if let Some(shared) = &mut self.buffer {
            shared.changed(before, 0);
            while let Some((from, resume)) = shared.emptied(port) {
                self.ports[from as usize].control(now, resume, wire);
            }
        }
        freed
    }
}

impl<H, S: Program<H>, O: Wire<PayloadOf<H, S>>> Wire<PayloadOf<H, S>> for Egress<'_, H, S, O> {
    #[inline(always)]
    fn send(&mut self, edge: Outgoing, delay: Duration, frame: Frame<PayloadOf<H, S>>) {
        self.out.send(edge, delay, frame);
    }

    #[inline(always)]
    fn tx_done(&mut self, delay: Duration, port: u32) {
        self.out.tx_done(delay, port);
    }

    #[inline(always)]
    fn fault(&mut self, fault: impl Fn() -> Fault) {
        self.out.fault(fault);
    }

    #[inline(always)]
    fn departs(&mut self, hop: impl FnOnce() -> Hop, packet: &mut Packet<PayloadOf<H, S>>) {
        if let Payload::Transport(carried) = &mut packet.header {
            let hop = hop();
            S::departs(&mut self.state[hop.port as usize], &hop, carried);
        }
    }
}

impl<H, S: Program<H>, O: Out<H, S>> Asic<H, S> for Below<'_, H, S, O> {
    fn now(&self) -> Time {
        self.now
    }

    fn number(&self) -> u32 {
        self.chassis.number
    }

    fn next_hops(&self, dst: Address) -> &[u32] {
        let chassis = &self.chassis;
        if dst.switch != chassis.number {
            return chassis
                .next_hops(dst.switch)
                .map_or(&[], |hops| &hops.ports);
        }
        let port = dst.port as usize;
        chassis.here.get(port..=port).unwrap_or(&[])
    }

    fn ports(&self) -> &[Port<PayloadOf<H, S>>] {
        &self.chassis.ports
    }

    fn egress(&self, port: u32) -> &S::Egress {
        &self.chassis.egress[port as usize]
    }

    #[inline(always)]
    fn forward(&mut self, mut packet: PacketOf<H, S>) {
        let toward = self.chassis.toward(&mut packet);
        match toward.filter(|port| (*port as usize) < self.chassis.ports.len()) {
            Some(port) => self.send(port, packet),
            None => self.out.fault(|| Fault::Unroutable { dst: packet.dst }),
        }
    }

    #[inline(always)]
    fn send(&mut self, port: u32, packet: PacketOf<H, S>) {
        (self.chassis).enqueue(self.now, (self.from, port), packet, self.out);
    }

    fn tell(&mut self, port: u32, class: u8, bytes: u32, message: S::Message) {
        let here = Address {
            switch: self.chassis.number,
            port,
        };
        let packet = Packet {
            dst: here,
            src: here,
            bytes,
            entropy: 0,
            rank: 0,
            class,
            ecn: Ecn::NotEct,
            trim: Trimming::Never,
            header: Payload::Message(message),
        };
        (self.chassis).enqueue(self.now, (NONE, port), packet, self.out);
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
