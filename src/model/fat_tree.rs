//! the fat tree of Al-Fares, Loukissas and Vahdat (SIGCOMM 2008): switches of
//! `k` ports in three tiers, `k^3 / 4` hosts, every link alike

use super::app::Application;
use super::directory::HostId;
use super::host::Transport;
use super::network::{Network, NetworkError, SwitchId};
use super::port::{Link, Queue};
use super::program::Program;
use crate::kernel::Duration;

pub struct FatTree {
    /// edge switch by edge switch, pod by pod
    pub hosts: Vec<HostId>,
    /// port `p` of a core switch leads to pod `p`: to the first aggregation switch there
    /// from the first `k / 2` core switches, to the second from the next
    pub cores: Vec<SwitchId>,
}

impl FatTree {
    /// `k` is even. `stack` makes the transport and the application of each host from its
    /// number. queues: of every switch port, then of every host port
    pub fn new<T: Transport, A: Application, S: Program<T::Header>>(
        network: &mut Network<T, A, S>,
        k: u32,
        (latency, link): (Duration, Link),
        (switch, host): (&[Queue], &[Queue]),
        mut stack: impl FnMut(u32) -> (T, A),
    ) -> Result<FatTree, NetworkError> {
        if k == 0 || !k.is_multiple_of(2) {
            return Err(NetworkError::FatTree(k));
        }
        let half = k / 2;
        let cores: Vec<_> = (0..half * half).map(|_| network.switch(latency)).collect();
        let mut hosts = Vec::new();
        for _pod in 0..k {
            let aggregation: Vec<_> = (0..half).map(|_| network.switch(latency)).collect();
            for _edge in 0..half {
                let edge = network.switch(latency);
                for up in &aggregation {
                    network.link(edge, *up, link, switch)?;
                }
                for _ in 0..half {
                    let (transport, app) = stack(hosts.len() as u32);
                    hosts.push(network.host(edge, link, (switch, host), transport, app)?);
                }
            }
            for (up, cores) in aggregation.iter().zip(cores.chunks(half as usize)) {
                for core in cores {
                    network.link(*up, *core, link, switch)?;
                }
            }
        }
        Ok(FatTree { hosts, cores })
    }
}
