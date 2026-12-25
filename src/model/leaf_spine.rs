//! two tiers: every leaf switch has a link to every spine switch, and hosts attach to
//! the leaves. the network of pFabric (SIGCOMM 2013) is 9 leaves, 4 spines and 16
//! hosts a leaf. several planes are that many such fabrics side by side, each host with
//! a port on every one, as the multi-plane networks of the MRC paper (arXiv 2605.04333)

use super::app::Application;
use super::directory::HostId;
use super::host::Transport;
use super::network::{Network, NetworkError};
use super::port::{Link, Queue};
use crate::kernel::Duration;

pub struct LeafSpine {
    /// leaf by leaf
    pub hosts: Vec<HostId>,
}

impl LeafSpine {
    /// one plane. `stack` makes the transport and the application of each host from its
    /// number. `latency` is that of every switch. queues: of every switch port, then of
    /// every host port
    pub fn new<T: Transport, A: Application>(
        network: &mut Network<T, A>,
        shape: (u32, u32, u32),
        links: (Duration, Link, Link),
        queues: (&[Queue], &[Queue]),
        stack: impl FnMut(u32) -> (T, A),
    ) -> Result<LeafSpine, NetworkError> {
        LeafSpine::planes(network, 1, shape, links, queues, stack)
    }

    /// `planes` fabrics of the same shape. port `p` of a host is on plane `p`, at the
    /// leaf of its number there
    pub fn planes<T: Transport, A: Application>(
        network: &mut Network<T, A>,
        planes: u32,
        (leaves, spines, per_leaf): (u32, u32, u32),
        (latency, host_link, fabric_link): (Duration, Link, Link),
        (switch, host): (&[Queue], &[Queue]),
        mut stack: impl FnMut(u32) -> (T, A),
    ) -> Result<LeafSpine, NetworkError> {
        let mut hosts = Vec::new();
        for plane in 0..planes {
            let above: Vec<_> = (0..spines).map(|_| network.switch(latency)).collect();
            for at in 0..leaves {
                let leaf = network.switch(latency);
                for spine in &above {
                    network.link(leaf, *spine, fabric_link, switch)?;
                }
                for number in at * per_leaf..(at + 1) * per_leaf {
                    if plane > 0 {
                        network.attach(hosts[number as usize], leaf, host_link, (switch, host))?;
                        continue;
                    }
                    let (transport, app) = stack(number);
                    hosts.push(network.host(leaf, host_link, (switch, host), transport, app)?);
                }
            }
        }
        Ok(LeafSpine { hosts })
    }
}
