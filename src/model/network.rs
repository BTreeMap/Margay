//! puts a network together: switches, hosts, links, and the routes that follow.
//! simplified: routes are those of the circuits joined before the run, and stay

use super::host::{Host, Transport};
use super::ocs::{Fiber, Ocs};
use super::packet::Address;
use super::port::{Class, Link, Port, WhileDown};
use super::random::Random;
use super::switch::{Among, Switch};
use super::{Device, Event};
use crate::kernel::{Duration, InputError, Inputs, NodeId, Time};
use std::collections::{BTreeMap, VecDeque};

/// number of a switch, in the order switches were added
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Debug)]
pub struct SwitchId(pub u32);

/// number of an optical circuit switch, in the order they were added
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Debug)]
pub struct OcsId(pub u32);

/// the sending end of a link
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum PortOf {
    /// of a switch: its port of that number
    Switch(SwitchId, u32),
    /// of the host at that address
    Host(Address),
}

impl From<(SwitchId, u32)> for PortOf {
    fn from((switch, port): (SwitchId, u32)) -> PortOf {
        PortOf::Switch(switch, port)
    }
}

impl From<Address> for PortOf {
    fn from(host: Address) -> PortOf {
        PortOf::Host(host)
    }
}

/// a network being described
pub struct Network<T: Transport> {
    seed: u64,
    among: Among,
    /// bytes of a packet a switch waits for, if not all
    head: Option<u32>,
    /// per switch: time inside it, then the far end of each port
    switches: Vec<(Duration, Vec<End>)>,
    hosts: Vec<(Address, T)>,
    /// in the order made, which at each end is the order of its ports
    cables: Vec<Cable>,
    optical: Vec<Optical>,
    starts: Vec<(Time, usize, T::Start)>,
    /// when, at which optical circuit switch, which port, joined to what
    changes: Vec<(Time, u32, u32, Option<u32>)>,
    /// when, at which end, which port, until when, and its packets meanwhile
    downs: Vec<(Time, End, u32, Time, WhileDown)>,
}

#[derive(Clone, Copy)]
enum End {
    Switch(u32),
    Host(usize),
    /// an optical circuit switch, and its port
    Ocs(u32, u32),
}

/// an optical circuit switch being described
struct Optical {
    moves: Duration,
    ports: Vec<Lightpath>,
}

/// a port of an optical circuit switch being described
struct Lightpath {
    /// at its far end
    switch: u32,
    lock: Duration,
    /// joined to before the run
    partner: Option<u32>,
}

/// two ends, and the link and the queues of each way: from the first end, then from the
/// second
struct Cable {
    ends: [End; 2],
    links: [Link; 2],
    classes: [Vec<Class>; 2],
}

impl Cable {
    /// each way: its sending end, its far end, its link, its queues
    fn ways(&self) -> impl Iterator<Item = (End, End, &Link, &[Class])> {
        let [a, b] = self.ends;
        let sides = [(a, b), (b, a)].into_iter().zip(&self.links);
        sides
            .zip(&self.classes)
            .map(|(((near, far), link), classes)| (near, far, link, &classes[..]))
    }
}

/// a network ready to run
#[non_exhaustive]
pub struct Built<T: Transport> {
    /// what the kernel starts from
    pub inputs: Inputs<Device<T>>,
    /// node of each switch, by its number
    pub switches: Vec<NodeId>,
    /// node of each host, in the order hosts were added
    pub hosts: Vec<NodeId>,
    /// node of each optical circuit switch, by its number
    pub ocs: Vec<NodeId>,
}

/// a description the builder refuses
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum NetworkError {
    /// no switch has this number
    NoSuchSwitch(SwitchId),
    /// no host has this address
    NoSuchHost(Address),
    /// no optical circuit switch has this number
    NoSuchOcs(OcsId),
    /// the switch has no port of this number, or would join it to itself
    NoSuchPort(u32),
    /// refused by the kernel
    Input(InputError),
}

impl From<InputError> for NetworkError {
    fn from(error: InputError) -> NetworkError {
        NetworkError::Input(error)
    }
}

impl std::fmt::Display for NetworkError {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        match self {
            NetworkError::NoSuchSwitch(switch) => write!(f, "no switch {}", switch.0),
            NetworkError::NoSuchHost(host) => {
                write!(f, "no host at port {} of switch {}", host.port, host.switch)
            }
            NetworkError::NoSuchOcs(ocs) => write!(f, "no optical circuit switch {}", ocs.0),
            NetworkError::NoSuchPort(port) => {
                write!(f, "no port {port}, or port {port} joined to itself")
            }
            NetworkError::Input(error) => error.fmt(f),
        }
    }
}

impl std::error::Error for NetworkError {}

/// purpose of the stream a switch salts its hash with. ports use their numbers
const SALT: u32 = u32::MAX;

impl<T: Transport> Network<T> {
    /// an empty network. `seed` is the one source of its randomness
    pub fn new(seed: u64) -> Network<T> {
        Network {
            seed,
            among: Among::Hash,
            head: None,
            switches: Vec::new(),
            hosts: Vec::new(),
            cables: Vec::new(),
            optical: Vec::new(),
            starts: Vec::new(),
            changes: Vec::new(),
            downs: Vec::new(),
        }
    }

    /// how its switches choose among equal paths. by hash unless told
    pub fn among(&mut self, among: Among) {
        self.among = among;
    }

    /// switches cut through: each acts on a packet once its first `bytes` have arrived, and
    /// its time inside counts from there. with 0 that time is first bit in to first bit out,
    /// as chip makers give it. every link into a switch must be as fast as the links out
    pub fn cut_through(&mut self, bytes: u32) {
        self.head = Some(bytes);
    }

    /// adds a switch that takes `inside` from the last bit in to the queue
    pub fn switch(&mut self, inside: Duration) -> SwitchId {
        self.switches.push((inside, Vec::new()));
        SwitchId(self.switches.len() as u32 - 1)
    }

    /// links two switches. `link.delay` is the cable, `classes` the queues at both ends.
    /// two links where the ways differ: from `a` to `b`, then back
    pub fn link(
        &mut self,
        a: SwitchId,
        b: SwitchId,
        link: impl Into<[Link; 2]>,
        classes: &[Class],
    ) -> Result<(), NetworkError> {
        self.ports(a)?;
        self.ports(b)?;
        let (a, b) = (End::Switch(a.0), End::Switch(b.0));
        self.cable(a, b, link.into(), [classes.to_vec(), classes.to_vec()]);
        Ok(())
    }

    /// adds a host at `switch`. `link.delay` is the cable. queues: of the switch's port, of
    /// the host's. two links where the ways differ: to the host, then from it
    pub fn host(
        &mut self,
        switch: SwitchId,
        link: impl Into<[Link; 2]>,
        (down, up): (&[Class], &[Class]),
        transport: T,
    ) -> Result<Address, NetworkError> {
        let address = Address {
            switch: switch.0,
            port: self.ports(switch)?,
        };
        let ends = (End::Switch(address.switch), End::Host(self.hosts.len()));
        self.cable(ends.0, ends.1, link.into(), [down.to_vec(), up.to_vec()]);
        self.hosts.push((address, transport));
        Ok(address)
    }

    /// adds an optical circuit switch. a circuit it makes is dark for `moves`
    pub fn ocs(&mut self, moves: Duration) -> OcsId {
        let ports = Vec::new();
        self.optical.push(Optical { moves, ports });
        OcsId(self.optical.len() as u32 - 1)
    }

    /// runs a fiber from `switch` to the next port of `ocs` and gives that port's number.
    /// `link` and `classes` are the switch's way out. its receiver needs `lock` once light
    /// returns
    pub fn fiber(
        &mut self,
        switch: SwitchId,
        ocs: OcsId,
        link: Link,
        classes: &[Class],
        lock: Duration,
    ) -> Result<u32, NetworkError> {
        self.ports(switch)?;
        let ports = &mut self.optical(ocs)?.ports;
        let port = ports.len() as u32;
        ports.push(Lightpath {
            switch: switch.0,
            lock,
            partner: None,
        });
        let ends = (End::Switch(switch.0), End::Ocs(ocs.0, port));
        self.cable(ends.0, ends.1, [link; 2], [classes.to_vec(), Vec::new()]);
        Ok(port)
    }

    /// joins two ports of `ocs` before the run. each leaves the partner it had
    pub fn join(&mut self, ocs: OcsId, a: u32, b: u32) -> Result<(), NetworkError> {
        let ports = &mut self.optical(ocs)?.ports;
        if a == b || a.max(b) as usize >= ports.len() {
            return Err(NetworkError::NoSuchPort(a.max(b)));
        }
        for port in [a, b] {
            if let Some(left) = ports[port as usize].partner.take() {
                ports[left as usize].partner = None;
            }
        }
        (ports[a as usize].partner, ports[b as usize].partner) = (Some(b), Some(a));
        Ok(())
    }

    /// at `time`, `ocs` joins `port` to `to`, or to nothing. joined to `to` already, it
    /// stays lit
    pub fn change(
        &mut self,
        time: Time,
        ocs: OcsId,
        port: u32,
        to: Option<u32>,
    ) -> Result<(), NetworkError> {
        let ports = self.optical(ocs)?.ports.len();
        let most = port.max(to.unwrap_or(port));
        if to == Some(port) || most as usize >= ports {
            return Err(NetworkError::NoSuchPort(most));
        }
        self.changes.push((time, ocs.0, port, to));
        Ok(())
    }

    /// at `time` the link goes down for what `port` sends, until `until`
    pub fn down(
        &mut self,
        time: Time,
        port: impl Into<PortOf>,
        until: Time,
        packets: WhileDown,
    ) -> Result<(), NetworkError> {
        let (end, port) = match port.into() {
            PortOf::Switch(switch, port) if port < self.ports(switch)? => {
                (End::Switch(switch.0), port)
            }
            PortOf::Switch(_, port) => return Err(NetworkError::NoSuchPort(port)),
            PortOf::Host(host) => (End::Host(self.index(host)?), 0),
        };
        self.downs.push((time, end, port, until, packets));
        Ok(())
    }

    /// adds an input event for the transport of `host`
    pub fn start(
        &mut self,
        time: Time,
        host: Address,
        start: T::Start,
    ) -> Result<(), NetworkError> {
        let host = self.index(host)?;
        self.starts.push((time, host, start));
        Ok(())
    }

    fn index(&self, host: Address) -> Result<usize, NetworkError> {
        let far = self
            .switches
            .get(host.switch as usize)
            .and_then(|(_, ports)| ports.get(host.port as usize));
        match far {
            Some(End::Host(index)) => Ok(*index),
            _ => Err(NetworkError::NoSuchHost(host)),
        }
    }

    fn ports(&self, switch: SwitchId) -> Result<u32, NetworkError> {
        let (_, ports) = self
            .switches
            .get(switch.0 as usize)
            .ok_or(NetworkError::NoSuchSwitch(switch))?;
        Ok(ports.len() as u32)
    }

    fn optical(&mut self, ocs: OcsId) -> Result<&mut Optical, NetworkError> {
        self.optical
            .get_mut(ocs.0 as usize)
            .ok_or(NetworkError::NoSuchOcs(ocs))
    }

    fn cable(&mut self, a: End, b: End, links: [Link; 2], classes: [Vec<Class>; 2]) {
        for (near, far) in [(a, b), (b, a)] {
            if let End::Switch(switch) = near {
                self.switches[switch as usize].1.push(far);
            }
        }
        let ends = [a, b];
        self.cables.push(Cable {
            ends,
            links,
            classes,
        });
    }

    /// time a packet takes at `end` before it is queued
    fn inside(&self, end: End) -> Duration {
        match end {
            End::Switch(switch) => self.switches[switch as usize].0,
            End::Host(_) | End::Ocs(..) => Duration::ZERO,
        }
    }

    /// the switch that queues a packet sent toward `far`, with circuits as before the run
    fn beyond(&self, far: End) -> Option<u32> {
        match far {
            End::Switch(switch) => Some(switch),
            End::Host(_) => None,
            End::Ocs(ocs, port) => {
                let ports = &self.optical[ocs as usize].ports;
                let partner = ports[port as usize].partner?;
                Some(ports[partner as usize].switch)
            }
        }
    }

    /// hops from every switch to `to`, `u32::MAX` where there is no path
    fn hops(&self, to: usize) -> Vec<u32> {
        let mut hops = vec![u32::MAX; self.switches.len()];
        let mut reached = VecDeque::from([to]);
        hops[to] = 0;
        while let Some(switch) = reached.pop_front() {
            for far in &self.switches[switch].1 {
                if let Some(next) = self.beyond(*far)
                    && hops[next as usize] == u32::MAX
                {
                    hops[next as usize] = hops[switch] + 1;
                    reached.push_back(next as usize);
                }
            }
        }
        hops
    }

    /// nodes: switches by number, then hosts in the order added, then optical circuit
    /// switches by number
    pub fn build(self) -> Result<Built<T>, NetworkError> {
        let count = self.switches.len();
        let mut route = vec![vec![u32::MAX; count]; count];
        let mut paths = vec![BTreeMap::<Vec<u32>, u32>::new(); count];
        let mut homes = vec![false; count];
        self.hosts
            .iter()
            .for_each(|(address, _)| homes[address.switch as usize] = true);
        for to in (0..count).filter(|to| homes[*to]) {
            let hops = self.hops(to);
            for (switch, (_, ports)) in self.switches.iter().enumerate() {
                let nearer = |far: &End| {
                    let next = self.beyond(*far);
                    next.is_some_and(|next| {
                        hops[next as usize].checked_add(1) == Some(hops[switch])
                    })
                };
                let first: Vec<u32> = (0..)
                    .zip(ports)
                    .filter(|(_, far)| nearer(far))
                    .map(|(port, _)| port)
                    .collect();
                let known = paths[switch].len() as u32;
                route[switch][to] = *paths[switch].entry(first).or_insert(known);
            }
        }
        let ends = (count + self.hosts.len()) as u32;
        let node = |end: End| match end {
            End::Switch(switch) => NodeId(switch),
            End::Host(host) => NodeId(count as u32 + host as u32),
            End::Ocs(ocs, _) => NodeId(ends + ocs),
        };
        let mut ports: Vec<Vec<Port<T::Header>>> = (0..ends).map(|_| Vec::new()).collect();
        let mut fibers: Vec<Vec<Fiber>> = vec![Vec::new(); self.optical.len()];
        for cable in &self.cables {
            for (near, far, link, classes) in cable.ways() {
                if let End::Ocs(ocs, port) = near {
                    fibers[ocs as usize].push(Fiber {
                        speed: link.speed,
                        preamble: link.preamble,
                        delay: link.delay + self.inside(far),
                        lock: self.optical[ocs as usize].ports[port as usize].lock,
                    });
                    continue;
                }
                let (node, link) = (
                    node(near),
                    Link {
                        delay: link.delay + self.inside(far),
                        ..*link
                    },
                );
                let made = &mut ports[node.0 as usize];
                let number = made.len() as u32;
                let port = Port::new(
                    number,
                    link,
                    classes,
                    Random::new(self.seed, node.0, number),
                );
                made.push(match (far, self.head) {
                    (End::Switch(_), Some(bytes)) => port.heard_after(bytes),
                    _ => port,
                });
            }
        }
        let mut ports = ports.into_iter();
        let mut inputs = Inputs::new();
        let mut switches = Vec::new();
        for (number, (route, paths)) in (0..).zip(route.into_iter().zip(paths)) {
            let mut sets = vec![Vec::new(); paths.len()];
            paths
                .into_iter()
                .for_each(|(ports, set)| sets[set as usize] = ports);
            let salt = Random::new(self.seed, number, SALT).next();
            let switch = Switch::new(
                number,
                ports.next().unwrap_or_default(),
                (route, sets),
                (self.among, salt),
            );
            switches.push(inputs.node(Device::Switch(switch))?);
        }
        let mut hosts = Vec::new();
        for ((address, transport), mut ports) in self.hosts.into_iter().zip(ports) {
            // a host without a link cannot be made: `host` links it
            let Some(port) = ports.pop() else { continue };
            hosts.push(inputs.node(Device::Host(Host::new(address, port, transport)))?);
        }
        let mut ocs = Vec::new();
        for (optical, fibers) in self.optical.iter().zip(fibers) {
            let joined = (0..)
                .zip(&optical.ports)
                .filter_map(|(a, port)| Some((a, port.partner?)));
            let made = joined
                .filter(|(a, b)| a < b)
                .fold(Ocs::new(optical.moves, fibers), |ocs, (a, b)| {
                    ocs.joined(a, b)
                });
            ocs.push(inputs.node(Device::Ocs(made))?);
        }
        // an edge each way per link, in the order the ports were numbered
        for cable in &self.cables {
            for (near, far, link, _) in cable.ways() {
                let delay = link.delay
                    + match far {
                        End::Switch(switch) => self.switches[switch as usize].0,
                        End::Host(_) | End::Ocs(..) => Duration::ZERO,
                    };
                inputs.edge(node(near), node(far), delay)?;
            }
        }
        for (time, at, port, to) in self.changes {
            inputs.event(
                time,
                ocs[at as usize],
                Event::Reconfigure { port, peer: to },
            )?;
        }
        for (time, end, port, until, packets) in self.downs {
            let down = Event::LinkDown {
                port,
                until,
                packets,
            };
            inputs.event(time, node(end), down)?;
        }
        // after the links: a host that starts as its link goes down finds it down
        for (time, host, start) in self.starts {
            inputs.event(time, hosts[host], Event::Start(start))?;
        }
        Ok(Built {
            inputs,
            switches,
            hosts,
            ocs,
        })
    }
}
