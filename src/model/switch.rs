//! forwards a packet toward the switch its destination attaches to.
//! simplified: switch latency is part of the delay of the links into it, so a packet
//! is enqueued the instant it arrives here

use super::packet::{Address, Packet};
use super::port::{Port, WhileDown};
use super::{Out, Record};
use crate::kernel::Time;
use crate::rapid;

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

    pub fn ports(&self) -> &[Port<H>] {
        &self.ports
    }

    pub(super) fn forward<W, R>(
        &mut self,
        now: Time,
        mut packet: Packet<H>,
        out: &mut Out<H, W, R>,
    ) {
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

    pub(super) fn tx_done<W, R>(&mut self, now: Time, port: u32, out: &mut Out<H, W, R>) {
        self.ports[port as usize].tx_done(now, out);
    }

    pub(super) fn link_down<W, R>(
        &mut self,
        now: Time,
        port: u32,
        down: (Time, WhileDown),
        out: &mut Out<H, W, R>,
    ) {
        if let Some(port) = self.ports.get_mut(port as usize) {
            port.link_down(now, down, out);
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
