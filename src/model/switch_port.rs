//! an output port of a switch as a node of its own, where the ports of a switch share
//! nothing: no buffer, and no program that forwards. whoever sends to the switch looks up
//! the port. a packet is queued where and when it would be in a `Switch`

use super::cbfc::CreditUpdate;
use super::packet::{Frame, Packet};
use super::port::{Outage, Port};
use super::program::{HeadersOf, Hop, Program};
use super::routes::{Far, Onward};
use super::{Loss, Record, Timer, Wire};
use crate::kernel::{Duration, OutEdge, Outbox, Time};

#[derive(Clone)]
pub struct SwitchPort<H, S: Program<H> = ()> {
    /// at its switch. at this node it is port 0
    number: u32,
    port: Port<HeadersOf<H, S>>,
    state: S::Egress,
    far: Far,
}

/// the outbox as the port sees it, with the program for a packet that departs
struct Egress<'a, H, S: Program<H>, O> {
    number: u32,
    state: &'a mut S::Egress,
    onward: Onward<'a, O>,
}

impl<H, S: Program<H>, O> Wire<HeadersOf<H, S>> for Egress<'_, H, S, O>
where
    for<'a> Onward<'a, O>: Wire<HeadersOf<H, S>>,
{
    #[inline(always)]
    fn send(&mut self, edge: OutEdge, delay: Duration, frame: Frame<HeadersOf<H, S>>) {
        self.onward.send(edge, delay, frame);
    }

    #[inline(always)]
    fn tx_done(&mut self, delay: Duration, port: u32) {
        self.onward.tx_done(delay, port);
    }

    fn credit_update(&mut self, delay: Duration, port: u32, update: CreditUpdate) {
        self.onward.credit_update(delay, port, update);
    }

    #[inline(always)]
    fn lost(&mut self, loss: impl Fn() -> Loss) {
        self.onward.lost(loss);
    }

    #[inline(always)]
    fn departs(
        &mut self,
        hop: impl FnOnce(&Packet<HeadersOf<H, S>>) -> Hop,
        packet: &mut Packet<HeadersOf<H, S>>,
    ) {
        let hop = Hop {
            port: self.number,
            ..hop(packet)
        };
        if let Some((header, shim)) = packet.header.transport() {
            S::departs(self.state, &hop, header, shim);
        }
    }
}

type Wired<'a, H, S, O> = (&'a mut Port<HeadersOf<H, S>>, Egress<'a, H, S, O>);

type Out<H, S, T, A, R, B> = Outbox<
    Frame<HeadersOf<H, S>>,
    Timer<T, A, <S as Program<H>>::Timer>,
    Record<R, B, <S as Program<H>>::Record>,
>;

impl<H, S: Program<H>> SwitchPort<H, S> {
    pub(super) fn new(
        program: &S,
        (switch, number): (u32, u32),
        port: Port<HeadersOf<H, S>>,
        far: Far,
    ) -> SwitchPort<H, S> {
        SwitchPort {
            number,
            port,
            state: program.egress(switch, number),
            far,
        }
    }

    /// its number at its switch
    pub fn number(&self) -> u32 {
        self.number
    }

    pub fn port(&self) -> &Port<HeadersOf<H, S>> {
        &self.port
    }

    #[inline(always)]
    fn parts<'a, O>(&'a mut self, out: &'a mut O) -> Wired<'a, H, S, O> {
        let egress = Egress {
            number: self.number,
            state: &mut self.state,
            onward: Onward {
                far: &mut self.far,
                out,
            },
        };
        (&mut self.port, egress)
    }

    #[inline(always)]
    pub(super) fn receive<T, A, R, B>(
        &mut self,
        now: Time,
        frame: Frame<HeadersOf<H, S>>,
        out: &mut Out<H, S, T, A, R, B>,
    ) {
        let (port, mut wire) = self.parts(out);
        if let Frame::Packet(packet) = frame {
            port.enqueue(now, packet, &mut wire);
        }
    }

    #[inline(always)]
    pub(super) fn tx_done<T, A, R, B>(&mut self, now: Time, out: &mut Out<H, S, T, A, R, B>) {
        let (port, mut wire) = self.parts(out);
        port.tx_done(now, &mut wire);
    }

    pub(super) fn link_down<T, A, R, B>(
        &mut self,
        now: Time,
        outage: Outage,
        out: &mut Out<H, S, T, A, R, B>,
    ) {
        let (port, mut wire) = self.parts(out);
        port.link_down(now, outage, &mut wire);
    }
}
