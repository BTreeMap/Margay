//! which switches the kernel takes in two parts (`Inputs::divide`): the ports that lead away
//! from the hosts, and the others. a packet that comes back on a shortest path of a Clos does
//! not go away again, so from port to port there is no loop between two switches, and a step
//! of the kernel is as long as the way from a host to its switch and back. (Dally and Seitz,
//! 1987, look at loops of channels in the same way, for deadlocks)

use super::routes::Routes;
use crate::kernel::Duration;
use std::collections::{BTreeMap, VecDeque};

/// one way of a link between two devices
#[derive(Clone, Copy)]
pub(super) struct Way {
    /// the switch that sends, none for a host, and its port
    pub from: (Option<u32>, u32),
    /// what a message takes at least
    pub minimum: Duration,
}

/// a bit for each port of a switch
pub(super) type Ports = Box<[u64]>;

#[inline(always)]
pub(super) fn has(ports: &[u64], port: u32) -> bool {
    ports[port as usize / 64] >> (port % 64) & 1 == 1
}

/// by switch: the ports that lead away from the hosts. none if it is best taken whole.
/// `links`: both ways of each. `ports`: how many each switch has
pub(super) fn uplinks(
    links: &[[Way; 2]],
    routes: &[Routes],
    ports: &[usize],
) -> Vec<Option<Ports>> {
    let tiers = Tiers::new(links, routes.len());
    let up: Vec<Ports> = (0..)
        .zip(ports)
        .map(|(at, count)| tiers.up(at, *count))
        .collect();
    // the shortest loop with a switch further from the hosts, and of those that stay
    let around: Vec<Duration> = (0..routes.len()).map(|at| tiers.around(at)).collect();
    let mut shortest = tiers.shortest;
    let mut may: Vec<bool> = around.iter().map(|around| *around < shortest).collect();
    if may.contains(&true) {
        tiers.rule_out(routes, &up, &mut may);
    }
    for (_, around) in may.iter().zip(&around).filter(|(may, _)| !**may) {
        shortest = shortest.min(*around);
    }
    let best =
        |((up, around), may): ((Ports, Duration), bool)| (may && around < shortest).then_some(up);
    up.into_iter().zip(around).zip(may).map(best).collect()
}

struct Tiers {
    /// by switch: hops from the nearest one with a host
    tier: Vec<u32>,
    /// by switch, its links to others: port, the other, and the least time there and back
    links: Vec<Vec<(u32, usize, Duration)>>,
    /// loop between a host and its switch, or two switches of one tier
    shortest: Duration,
}

impl Tiers {
    fn new(ways: &[[Way; 2]], switches: usize) -> Tiers {
        let around = |[there, back]: &[Way; 2]| {
            let time = there.minimum.as_ps().saturating_add(back.minimum.as_ps());
            Duration::from_ps(time)
        };
        let mut tier = vec![u32::MAX; switches];
        let mut links = vec![Vec::new(); switches];
        let mut shortest = Duration::MAX;
        for both @ [there, back] in ways {
            match (there.from, back.from) {
                ((Some(a), to_b), (Some(b), to_a)) => {
                    links[a as usize].push((to_b, b as usize, around(both)));
                    links[b as usize].push((to_a, a as usize, around(both)));
                }
                ((Some(switch), _), _) | (_, (Some(switch), _)) => {
                    tier[switch as usize] = 0;
                    shortest = shortest.min(around(both));
                }
                _ => {}
            }
        }
        let mut next: VecDeque<usize> = (0..switches).filter(|at| tier[*at] == 0).collect();
        while let Some(at) = next.pop_front() {
            for (_, to, _) in &links[at] {
                if tier[*to] == u32::MAX {
                    tier[*to] = tier[at] + 1;
                    next.push_back(*to);
                }
            }
        }
        for (at, links) in links.iter().enumerate() {
            for (_, to, around) in links {
                if tier[*to] == tier[at] {
                    shortest = shortest.min(*around);
                }
            }
        }
        Tiers {
            tier,
            links,
            shortest,
        }
    }

    /// the links of a switch to those further from the hosts
    fn away(&self, at: usize) -> impl Iterator<Item = &(u32, usize, Duration)> {
        let own = self.tier[at];
        (self.links[at].iter()).filter(move |(_, to, _)| self.tier[*to] > own)
    }

    fn up(&self, at: usize, ports: usize) -> Ports {
        let mut bits = vec![0; ports.div_ceil(64)];
        for (port, ..) in self.away(at) {
            bits[*port as usize / 64] |= 1 << (port % 64);
        }
        bits.into()
    }

    fn around(&self, at: usize) -> Duration {
        let around = self.away(at).map(|(.., around)| *around);
        around.min().unwrap_or(Duration::MAX)
    }

    /// `may`, by switch: whether it can be divided. that ends where a packet that has come back
    /// goes away again, or where its port may not be asked for twice, as the parts do
    fn rule_out(&self, routes: &[Routes], up: &[Ports], may: &mut [bool]) {
        let goes = |at: usize, to: u32, away: bool| {
            let mut ports = routes[at].next_hops(to).iter();
            ports.any(|port| has(&up[at], *port) == away)
        };
        for (at, own) in routes.iter().enumerate() {
            let nearer = |to: usize| self.tier[to] < self.tier[at] && may[to];
            let back: BTreeMap<u32, usize> = (self.links[at].iter())
                .filter(|(_, to, _)| nearer(*to))
                .map(|(port, to, _)| (*port, *to))
                .collect();
            if back.is_empty() && (!may[at] || own.is_by_hash()) {
                continue;
            }
            for to in (0..routes.len() as u32).filter(|to| *to as usize != at) {
                let ports = own.next_hops(to);
                for next in ports.iter().filter_map(|port| back.get(port)) {
                    may[*next] &= *next == to as usize || !goes(*next, to, true);
                }
                may[at] &= ports.len() < 2 || own.is_by_hash() || !goes(at, to, false);
            }
        }
    }
}
