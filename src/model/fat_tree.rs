//! the fat tree of Al-Fares, Loukissas and Vahdat (SIGCOMM 2008): switches of
//! `k` ports in three tiers, `k^3 / 4` hosts, every link alike

use super::host::Transport;
use super::network::{Network, NetworkError};
use super::packet::Address;
use super::port::{Class, Line};
use crate::kernel::Duration;

/// a fat tree in a network
pub struct FatTree {
    half: u32,
    /// edge switch by edge switch, pod by pod
    pub hosts: Vec<Address>,
}

impl FatTree {
    /// adds the tree to `network`. `transport` makes the transport of each host from its number.
    /// queues: of every switch port, of every host port
    pub fn new<T: Transport>(
        network: &mut Network<T>,
        k: u32,
        (inside, line): (Duration, Line),
        (switch, host): (&[Class], &[Class]),
        mut transport: impl FnMut(u32) -> T,
    ) -> Result<FatTree, NetworkError> {
        let half = k / 2;
        let cores: Vec<_> = (0..half * half).map(|_| network.switch(inside)).collect();
        let mut hosts = Vec::new();
        for _pod in 0..k {
            let aggregation: Vec<_> = (0..half).map(|_| network.switch(inside)).collect();
            for _edge in 0..half {
                let edge = network.switch(inside);
                for up in &aggregation {
                    network.trunk(edge, *up, line, switch)?;
                }
                for _ in 0..half {
                    let number = hosts.len() as u32;
                    hosts.push(network.host(edge, line, (switch, host), transport(number))?);
                }
            }
            for (up, cores) in aggregation.iter().zip(cores.chunks(half as usize)) {
                for core in cores {
                    network.trunk(*up, *core, line, switch)?;
                }
            }
        }
        Ok(FatTree { half, hosts })
    }

    /// shortest paths between two hosts, by their numbers
    pub fn paths(&self, from: u32, to: u32) -> u32 {
        let (edge, pod) = (self.half, self.half * self.half);
        match (from / edge == to / edge, from / pod == to / pod) {
            (true, _) => 1,
            (false, true) => self.half,
            (false, false) => self.half * self.half,
        }
    }
}
