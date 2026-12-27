//! what a switch forwards by: the ports on the shortest paths to every other switch, and
//! which of them a packet takes

use super::cbfc::CreditUpdate;
use super::packet::{Address, Frame, Packet};
use super::{Loss, Record, Timer, Wire};
use crate::kernel::{Duration, OutEdge, Outbox};
use crate::rapid;
use std::collections::BTreeMap;
use std::sync::Arc;

/// how a switch picks one of its equal-cost next hops
#[derive(Clone, Copy, PartialEq, Eq, Default, Debug)]
#[non_exhaustive]
pub enum Multipath {
    /// hash of both addresses and the entropy value, salted per switch. a flow that keeps
    /// its entropy keeps its path, and a new entropy for each packet sprays
    #[default]
    Ecmp,
    /// the entropy value is the number of the path: `0..Directory::paths` name each
    /// shortest path once, and higher ones start over. a switch takes the part that picks
    /// its next hop and passes on the rest: with `n` next hops that lead to equally many
    /// paths, `entropy % n` and `entropy / n`. it numbers next hops by the switch they lead
    /// to, so that in a Clos wired alike everywhere a number is one path in both directions
    SourceRouting,
    /// a packet takes the next hop after that of the packet before it, whatever its flow.
    /// counted per link into a switch, and per switch where its ports share a buffer or
    /// run a program
    RoundRobin,
}

/// the routes of one switch
#[derive(Clone)]
pub(super) struct Routes {
    number: u32,
    multipath: Multipath,
    /// the last pick under `Multipath::RoundRobin`
    turn: u16,
    salt: u64,
    /// one for all switches it is the same for, as for all spines of a Clos: read for each
    /// packet, it stays in the cache
    table: Arc<Table>,
}

#[derive(PartialEq, Eq, PartialOrd, Ord, Default)]
pub(super) struct Table {
    /// per switch a packet may be for, its next hops: `ports[first..first + count]`
    next_hops: Vec<(u32, u32)>,
    ports: Vec<u32>,
    /// beside each port, the shortest paths by way of it and of those before it in its set.
    /// 0 in a set whose ports all lead to as many, as in a Clos
    through: Vec<u32>,
}

/// a table in the making
pub(super) struct Draft {
    table: Table,
    /// where each set of next hops is, by the ports and the shortest paths from each
    sets: BTreeMap<Vec<(u32, u32)>, (u32, u32)>,
}

impl Draft {
    /// in a network of this many switches
    pub(super) fn new(switches: usize) -> Draft {
        let next_hops = vec![(0, 0); switches];
        Draft {
            table: Table {
                next_hops,
                ..Table::default()
            },
            sets: BTreeMap::new(),
        }
    }

    /// `ports` are the next hops to switch `to`, in order, each with the number of shortest
    /// paths from the switch it leads to
    pub(super) fn set(&mut self, to: u32, ports: Vec<(u32, u32)>) {
        let table = &mut self.table;
        table.next_hops[to as usize] = match self.sets.get(&ports) {
            Some(set) => *set,
            None => {
                let set = (table.ports.len() as u32, ports.len() as u32);
                table.ports.extend(ports.iter().map(|(port, _)| port));
                let alike = ports.windows(2).all(|pair| pair[0].1 == pair[1].1);
                let sums = ports.iter().scan(0u32, |sum, (_, paths)| {
                    *sum = sum.saturating_add(*paths);
                    Some(if alike { 0 } else { *sum })
                });
                table.through.extend(sums);
                self.sets.insert(ports, set);
                set
            }
        };
    }

    /// of switch `number`. what it says of the way to `number` itself, which nothing reads,
    /// is made the same as for a neighbour, so that switches alike get tables alike
    pub(super) fn done(mut self, number: u32) -> Table {
        let next_hops = &mut self.table.next_hops;
        let beside = if number == 0 { 1 } else { number - 1 };
        if let Some(beside) = next_hops.get(beside as usize).copied() {
            next_hops[number as usize] = beside;
        }
        self.table
    }
}

impl Routes {
    pub(super) fn new(number: u32, multipath: Multipath, salt: u64, table: Arc<Table>) -> Routes {
        Routes {
            number,
            multipath,
            turn: 0,
            salt,
            table,
        }
    }

    /// the ports on the shortest paths to switch `to`, another one, in order
    #[inline(always)]
    pub(super) fn next_hops(&self, to: u32) -> &[u32] {
        let Table {
            next_hops, ports, ..
        } = &*self.table;
        let (first, count) = next_hops.get(to as usize).copied().unwrap_or((0, 0));
        &ports[first as usize..][..count as usize]
    }

    /// the port `packet` leaves at. none if there is no route
    #[inline(always)]
    pub(super) fn toward<C>(&mut self, packet: &mut Packet<C>) -> Option<u32> {
        let mut turn = self.turn;
        let port = self.after(packet, &mut turn);
        // most networks have no turns, and then nothing is written here
        if turn != self.turn {
            self.turn = turn;
        }
        port
    }

    /// starts `Multipath::RoundRobin` somewhere else
    pub(super) fn begin(&mut self, turn: u16) {
        self.turn = turn;
    }

    /// `toward`, with the turn kept by the caller
    #[inline(always)]
    pub(super) fn after<C>(&self, packet: &mut Packet<C>, turn: &mut u16) -> Option<u32> {
        if packet.dst.switch == self.number {
            return Some(packet.dst.port);
        }
        let ports = self.next_hops(packet.dst.switch);
        if ports.len() < 2 {
            return ports.first().copied();
        }
        let count = ports.len() as u32;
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
            Multipath::SourceRouting => {
                let (pick, path) = self.follow(packet.dst.switch, packet.entropy);
                packet.entropy = path;
                pick
            }
            Multipath::RoundRobin => {
                *turn = (u32::from(*turn) + 1).checked_rem(count).unwrap_or(0) as u16;
                usize::from(*turn)
            }
        };
        ports.get(pick).copied()
    }

    /// the port that path `path` to switch `to` leaves at under source routing, and its
    /// number from there on
    pub(super) fn step(&self, to: u32, path: u32) -> Option<(u32, u32)> {
        let ports = self.next_hops(to);
        let (pick, path) = match ports.len() {
            0 | 1 => (0, path),
            _ => self.follow(to, path),
        };
        Some((*ports.get(pick)?, path))
    }

    /// which next hop toward `to` path `path` takes, and its number from there on
    fn follow(&self, to: u32, path: u32) -> (usize, u32) {
        let (first, count) = self.table.next_hops[to as usize];
        let through = &self.table.through[first as usize..][..count as usize];
        let all = through[through.len() - 1];
        if all == 0 {
            return ((path % count) as usize, path / count);
        }
        let path = path % all;
        let pick = through.partition_point(|through| *through <= path);
        let before = pick.checked_sub(1).map_or(0, |before| through[before]);
        (pick, path - before)
    }
}

/// what a link leads to, for the port that sends on it
#[derive(Clone)]
pub(super) enum Far {
    Node,
    /// a switch whose ports run each on its own: a packet goes to one of its ports
    /// `first..first + count`, and the sender finds out which
    Ports {
        routes: Routes,
        first: u32,
        count: u32,
    },
}

/// the outbox of a node, for a port that sends to `far`
pub(super) struct Onward<'a, O> {
    pub(super) far: &'a mut Far,
    pub(super) out: &'a mut O,
}

impl<P, T, A, S, R, B, Q> Wire<P>
    for Onward<'_, Outbox<Frame<P>, Timer<T, A, S>, Record<R, B, Q>>>
{
    #[inline(always)]
    fn send(&mut self, edge: OutEdge, delay: Duration, mut frame: Frame<P>) {
        let Far::Ports {
            routes,
            first,
            count,
        } = &mut *self.far
        else {
            return self.out.send(edge, delay, frame);
        };
        let Frame::Packet(packet) = &mut frame else {
            unreachable!("ports that run on their own share no buffer, so none is paused");
        };
        let port = routes.toward(packet);
        let member = port.and_then(|port| port.checked_sub(*first));
        match member.filter(|member| member < count) {
            Some(member) => self.out.send_to(edge, member, delay, frame),
            None => {
                let dst = packet.dst;
                self.out.lost(|| Loss::Unroutable { dst });
            }
        }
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
}
