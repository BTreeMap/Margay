//! two tiers: every leaf switch has a link to every spine switch, and hosts attach to
//! the leaves. the network of pFabric (SIGCOMM 2013) is 9 leaves, 4 spines and 16
//! hosts a leaf

use super::host::Transport;
use super::network::{Network, NetworkError};
use super::packet::Address;
use super::port::{Link, Queue};
use crate::kernel::Duration;

pub struct LeafSpine {
    per_leaf: u32,
    spines: u32,
    /// leaf by leaf
    pub hosts: Vec<Address>,
}

impl LeafSpine {
    /// `transport` makes the transport of each host from its number. `latency` is that of
    /// every switch. queues: of every switch port, then of every host port
    pub fn new<T: Transport>(
        network: &mut Network<T>,
        (leaves, spines, per_leaf): (u32, u32, u32),
        (latency, host_link, fabric_link): (Duration, Link, Link),
        (switch, host): (&[Queue], &[Queue]),
        mut transport: impl FnMut(u32) -> T,
    ) -> Result<LeafSpine, NetworkError> {
        let above: Vec<_> = (0..spines).map(|_| network.switch(latency)).collect();
        let mut hosts = Vec::new();
        for _ in 0..leaves {
            let leaf = network.switch(latency);
            for spine in &above {
                network.link(leaf, *spine, fabric_link, switch)?;
            }
            for _ in 0..per_leaf {
                let number = hosts.len() as u32;
                hosts.push(network.host(leaf, host_link, (switch, host), transport(number))?);
            }
        }
        Ok(LeafSpine {
            per_leaf,
            spines,
            hosts,
        })
    }

    /// number of shortest paths between two hosts, by host number
    pub fn paths(&self, from: u32, to: u32) -> u32 {
        match from / self.per_leaf == to / self.per_leaf {
            true => 1,
            false => self.spines,
        }
    }
}
