//! forwards a packet toward the switch its destination hangs off.
//! simplified: the time a real switch takes inside is part of the links into
//! it, so a packet is queued the instant it arrives here

use super::packet::{Address, Packet};
use super::port::Port;
use super::{Event, Record};
use crate::kernel::{Outbox, Time};
use crate::rapid;

/// a switch
#[derive(Clone)]
pub struct Switch<H> {
    number: u32,
    ports: Vec<Port<H>>,
    /// per switch a packet may be for: which of `paths` leads there
    route: Vec<u32>,
    /// sets of ports, each the first hops of the shortest paths to some switch
    paths: Vec<Vec<u32>>,
    salt: u64,
    multipath: Multipath,
}

/// how a switch picks one of its equal-cost next hops
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Multipath {
    /// hash of both addresses and the entropy value, salted per switch. a flow that keeps
    /// its entropy keeps its path, and a new entropy for each packet sprays
    Ecmp,
    /// the entropy value is the path: with `n` next hops, take `entropy % n` and pass on
    /// `entropy / n`
    SourceRouting,
}

impl<H> Switch<H> {
    /// switch `number`. `paths[route[s]]`: the ports toward switch `s`
    pub fn new(
        number: u32,
        ports: Vec<Port<H>>,
        (route, paths): (Vec<u32>, Vec<Vec<u32>>),
        (multipath, salt): (Multipath, u64),
    ) -> Switch<H> {
        Switch {
            number,
            ports,
            route,
            paths,
            salt,
            multipath,
        }
    }

    /// ports, by number
    pub fn ports(&self) -> &[Port<H>] {
        &self.ports
    }

    pub(super) fn handle<W, S, R>(
        &mut self,
        now: Time,
        event: Event<H, W, S>,
        out: &mut Outbox<Event<H, W, S>, Record<R>>,
    ) {
        let mut packet = match event {
            Event::Packet(packet) => packet,
            Event::TxDone(port) => {
                self.ports[port as usize].tx_done(now, out);
                return;
            }
            Event::LinkDown {
                port,
                until,
                packets,
            } => {
                if let Some(port) = self.ports.get_mut(port as usize) {
                    port.link_down(now, (until, packets), out);
                }
                return;
            }
            Event::Timer(_) | Event::Start(_) | Event::Reconfigure { .. } => return,
        };
        match self
            .toward(&mut packet)
            .and_then(|port| self.ports.get_mut(port as usize))
        {
            Some(port) => {
                port.enqueue(now, packet, out);
            }
            None => out.record(|| Record::Unroutable { dst: packet.dst }),
        }
    }

    fn toward(&self, packet: &mut Packet<H>) -> Option<u32> {
        if packet.dst.switch == self.number {
            return Some(packet.dst.port);
        }
        let ports = self
            .paths
            .get(*self.route.get(packet.dst.switch as usize)? as usize)?;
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
                ((u128::from(hash) * u128::from(count)) >> 64) as u32
            }
            Multipath::SourceRouting => {
                let digit = packet.entropy % count;
                packet.entropy /= count;
                digit
            }
        };
        ports.get(pick as usize).copied()
    }
}
