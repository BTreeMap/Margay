//! what every host knows of the network: where each host attaches, and how many
//! shortest paths lead from one switch with hosts to another

use super::packet::{Address, SwitchId};
use super::routes::Multipath;

/// a host, in the order hosts were added
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Debug)]
pub struct HostId(pub u32);

/// made by `Network::build`, the same for every host
#[derive(Clone, Debug, Default)]
pub struct Directory {
    /// addresses of host `h`, by port: `addresses[first[h]..first[h + 1]]`
    first: Vec<u32>,
    addresses: Vec<Address>,
    /// host at port `p` of switch `s`, `u32::MAX` for none: `hosts[ports[s] + p]`
    ports: Vec<u32>,
    hosts: Vec<u32>,
    /// per switch: its number among the switches hosts attach to, `u32::MAX` for none
    edge: Vec<u32>,
    edges: u32,
    /// shortest paths from edge switch `a` to edge switch `b`: `paths[a * edges + b]`.
    /// 16 MiB at 2,048 such switches
    paths: Vec<u32>,
    multipath: Multipath,
}

impl Directory {
    /// `hosts`: the addresses of each, by port. `ports`: per switch, how many it has
    pub(super) fn new(hosts: &[Vec<Address>], ports: &[u32], multipath: Multipath) -> Directory {
        let mut directory = Directory {
            first: vec![0],
            edge: vec![u32::MAX; ports.len()],
            multipath,
            ..Directory::default()
        };
        for count in ports {
            directory.ports.push(directory.hosts.len() as u32);
            directory.hosts.extend((0..*count).map(|_| u32::MAX));
        }
        for (host, addresses) in (0..).zip(hosts) {
            for address in addresses {
                let at = directory.ports[address.switch().0 as usize] + address.port();
                directory.hosts[at as usize] = host;
                let edge = &mut directory.edge[address.switch().0 as usize];
                if *edge == u32::MAX {
                    *edge = directory.edges;
                    directory.edges += 1;
                }
            }
            directory.addresses.extend(addresses);
            directory.first.push(directory.addresses.len() as u32);
        }
        directory.paths = vec![0; (directory.edges as usize).pow(2)];
        directory
    }

    /// `from[s]`: shortest paths from switch `s` to switch `to`, where hosts attach
    pub(super) fn set_paths(&mut self, to: u32, from: &[u32]) {
        let (b, edges) = (self.edge[to as usize] as usize, self.edges as usize);
        for (a, count) in self.edge.iter().zip(from) {
            if *a != u32::MAX {
                self.paths[*a as usize * edges + b] = *count;
            }
        }
    }

    /// how every switch picks a next hop: what an entropy value means
    pub fn multipath(&self) -> Multipath {
        self.multipath
    }

    /// where each port of `host` attaches, by port. empty for a host that is not there
    pub fn addresses(&self, host: HostId) -> &[Address] {
        let ends = (self.first.get(host.0 as usize)).zip(self.first.get(host.0 as usize + 1));
        ends.map_or(&[], |(first, end)| {
            &self.addresses[*first as usize..*end as usize]
        })
    }

    /// where port `port` of `host` attaches
    pub fn address(&self, host: HostId, port: u32) -> Option<Address> {
        self.addresses(host).get(port as usize).copied()
    }

    /// the ports of `from` that lead to `to`, where hosts have one port in a fabric of their
    /// rack alone and another in that of all. every port both have, if no path is known, as
    /// over circuits
    pub fn ports(&self, from: HostId, to: HostId) -> impl Iterator<Item = u32> {
        let leads = move || {
            let ends = self.addresses(from).iter().zip(self.addresses(to));
            ends.map(|(a, b)| self.paths(*a, *b) > 0)
        };
        let known = leads().any(|leads| leads);
        let ports = (0..)
            .zip(leads())
            .filter(move |(_, leads)| *leads || !known);
        ports.map(|(port, _)| port)
    }

    /// the host that attaches at `address`
    pub fn host(&self, address: Address) -> Option<HostId> {
        let first = self.ports.get(address.switch().0 as usize)?;
        let end = (self.ports.get(address.switch().0 as usize + 1))
            .map_or(self.hosts.len(), |end| *end as usize);
        let at = (*first as usize).checked_add(address.port() as usize)?;
        let host = self.hosts[..end].get(at)?;
        (*host != u32::MAX).then_some(HostId(*host))
    }

    /// the hosts that attach at `switch`, by port
    pub fn hosts_at(&self, switch: SwitchId) -> impl Iterator<Item = HostId> {
        let first = self.ports.get(switch.0 as usize).copied().unwrap_or(0) as usize;
        let end = self.ports.get(switch.0 as usize + 1);
        let end = end.map_or(self.hosts.len(), |end| *end as usize);
        let hosts = self.hosts[first.min(end)..end].iter();
        hosts
            .filter(|host| **host != u32::MAX)
            .map(|host| HostId(*host))
    }

    /// shortest paths from the switch of `from` to the switch of `to`, `u32::MAX` if more.
    /// 0 if there is none, or if no host attaches at one of the two
    pub fn paths(&self, from: Address, to: Address) -> u32 {
        let edge = |address: Address| {
            (self.edge.get(address.switch().0 as usize)).filter(|edge| **edge != u32::MAX)
        };
        let (Some(a), Some(b)) = (edge(from), edge(to)) else {
            return 0;
        };
        self.paths[*a as usize * self.edges as usize + *b as usize]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(switch: u32, port: u32) -> Address {
        Address::new(SwitchId(switch), port)
    }

    /// three switches of 2, 3 and 1 ports. hosts at switch 0 and switch 1, one of them
    /// on both
    #[test]
    fn hosts_addresses_and_paths_are_found() {
        let hosts = [vec![at(0, 1)], vec![at(1, 0), at(0, 0)], vec![at(1, 2)]];
        let mut directory = Directory::new(&hosts, &[2, 3, 1], Multipath::Ecmp);
        directory.set_paths(0, &[1, 4, 9]);
        directory.set_paths(1, &[5, 1, 9]);
        assert_eq!(directory.addresses(HostId(1)), [at(1, 0), at(0, 0)]);
        assert_eq!(directory.address(HostId(2), 0), Some(at(1, 2)));
        assert_eq!(directory.address(HostId(2), 1), None);
        assert!(directory.addresses(HostId(3)).is_empty());
        assert_eq!(directory.host(at(0, 0)), Some(HostId(1)));
        assert_eq!(directory.host(at(1, 2)), Some(HostId(2)));
        for nobody in [at(1, 1), at(0, 2), at(2, 0), at(3, 0), at(1, 3)] {
            assert_eq!(directory.host(nobody), None);
        }
        let there = |switch| directory.hosts_at(SwitchId(switch)).collect::<Vec<_>>();
        assert_eq!(there(0), [HostId(1), HostId(0)]);
        assert_eq!(there(1), [HostId(1), HostId(2)]);
        assert_eq!(there(2), []);
        assert_eq!(directory.paths(at(1, 0), at(0, 1)), 4);
        assert_eq!(directory.paths(at(0, 0), at(1, 2)), 5);
        assert_eq!(directory.paths(at(0, 0), at(0, 1)), 1);
        assert_eq!(directory.paths(at(2, 0), at(0, 0)), 0);
    }

    /// hosts 0 and 1 share switch 0, hosts 2 and 3 switch 1, and all switch 2
    #[test]
    fn a_port_that_leads_nowhere_is_left_out() {
        let hosts =
            |shared| [0, 1, 2, 3].map(|host| vec![at(host / 2, host % 2), at(shared, host)]);
        let ports = |directory: &Directory, from, to| -> Vec<u32> {
            directory.ports(HostId(from), HostId(to)).collect()
        };
        let mut directory = Directory::new(&hosts(2), &[2, 2, 4], Multipath::Ecmp);
        // no path is known yet
        assert_eq!(ports(&directory, 0, 2), [0, 1]);
        directory.set_paths(0, &[1, 0, 0]);
        directory.set_paths(1, &[0, 1, 0]);
        directory.set_paths(2, &[0, 0, 1]);
        assert_eq!(ports(&directory, 0, 1), [0, 1]);
        assert_eq!(ports(&directory, 0, 2), [1]);
        assert_eq!(ports(&directory, 3, 1), [1]);
    }
}
