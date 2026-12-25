//! two tiers: every leaf switch has a line to every spine switch, and hosts hang off
//! the leaves. the network of pFabric (SIGCOMM 2013) is 9 leaves, 4 spines and 16
//! hosts a leaf

use super::host::Transport;
use super::network::{Network, NetworkError};
use super::packet::Address;
use super::port::{Class, Line};
use crate::kernel::Duration;

/// leaves and spines in a network
pub struct LeafSpine {
    per_leaf: u32,
    spines: u32,
    /// leaf by leaf
    pub hosts: Vec<Address>,
}

impl LeafSpine {
    /// adds `leaves` leaves of `per_leaf` hosts each and `spines` spines to `network`.
    /// `transport` makes the transport of each host from its number.
    /// lines: of a host, between two switches. queues: of every switch port, of every host port
    pub fn new<T: Transport>(
        network: &mut Network<T>,
        (leaves, spines, per_leaf): (u32, u32, u32),
        (inside, access, trunk): (Duration, Line, Line),
        (switch, host): (&[Class], &[Class]),
        mut transport: impl FnMut(u32) -> T,
    ) -> Result<LeafSpine, NetworkError> {
        let above: Vec<_> = (0..spines).map(|_| network.switch(inside)).collect();
        let mut hosts = Vec::new();
        for _ in 0..leaves {
            let leaf = network.switch(inside);
            for spine in &above {
                network.trunk(leaf, *spine, trunk, switch)?;
            }
            for _ in 0..per_leaf {
                let number = hosts.len() as u32;
                hosts.push(network.host(leaf, access, (switch, host), transport(number))?);
            }
        }
        Ok(LeafSpine {
            per_leaf,
            spines,
            hosts,
        })
    }

    /// shortest paths between two hosts, by their numbers
    pub fn paths(&self, from: u32, to: u32) -> u32 {
        match from / self.per_leaf == to / self.per_leaf {
            true => 1,
            false => self.spines,
        }
    }
}
