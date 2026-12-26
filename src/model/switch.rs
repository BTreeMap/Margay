//! forwards a packet toward the switch its destination attaches to.
//! simplified: switch latency is part of the delay of the links into it, so a packet
//! is enqueued the instant it arrives here

use super::packet::{Address, Packet};
use super::port::{Port, WhileDown};
use super::{Fault, Wire};
use crate::kernel::Time;
use crate::rapid;

#[derive(Clone)]
pub struct Switch<H> {
    number: u32,
    ports: Vec<Port<H>>,
    /// per switch a packet may be for: which of `next_hops` leads there
    route: Vec<u32>,
    next_hops: Vec<NextHops>,
    salt: u64,
    multipath: Multipath,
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

impl<H> Switch<H> {
    /// switch `number`. `next_hops[route[s]]`: the ports toward switch `s`
    pub fn new(
        number: u32,
        ports: Vec<Port<H>>,
        (route, next_hops): (Vec<u32>, Vec<NextHops>),
        (multipath, salt): (Multipath, u64),
    ) -> Switch<H> {
        assert!(
            Port::are_numbered(ports.iter()),
            "port n of a switch has number n"
        );
        Switch {
            number,
            ports,
            route,
            next_hops,
            salt,
            multipath,
        }
    }

    pub fn ports(&self) -> &[Port<H>] {
        &self.ports
    }

    pub(super) fn forward(&mut self, now: Time, mut packet: Packet<H>, out: &mut impl Wire<H>) {
        match self
            .toward(&mut packet)
            .and_then(|port| self.ports.get_mut(port as usize))
        {
            Some(port) => {
                port.enqueue(now, packet, out);
            }
            None => out.fault(|| Fault::Unroutable { dst: packet.dst }),
        }
    }

    pub(super) fn tx_done(&mut self, now: Time, port: u32, out: &mut impl Wire<H>) {
        self.ports[port as usize].tx_done(now, out);
    }

    pub(super) fn link_down(
        &mut self,
        now: Time,
        port: u32,
        down: (Time, WhileDown),
        out: &mut impl Wire<H>,
    ) {
        if let Some(port) = self.ports.get_mut(port as usize) {
            port.link_down(now, down, out);
        }
    }

    fn toward(&self, packet: &mut Packet<H>) -> Option<u32> {
        if packet.dst.switch == self.number {
            return Some(packet.dst.port);
        }
        let next_hops = self
            .next_hops
            .get(*self.route.get(packet.dst.switch as usize)? as usize)?;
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
}
