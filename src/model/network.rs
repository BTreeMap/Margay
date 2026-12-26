//! builds a network: switches, hosts, links, and shortest-path routes.
//! simplified: routes follow the circuits connected before the run, and stay

use super::app::{Application, Arrivals};
use super::buffer::{Buffer, Shared};
use super::directory::{Directory, HostId};
use super::host::{Hears, Host, PortIn, Transport};
use super::ocs::{Fiber, Ocs};
use super::packet::Address;
use super::port::{Link, Port, Queue, WhileDown};
use super::program::Program;
use super::random::Random;
use super::routes::{Draft, Far, Multipath, Routes};
use super::switch::{Made, Switch};
use super::switch_port::SwitchPort;
use super::{Device, Input};
use crate::kernel::{Duration, InputError, Inputs, NodeId, Nodes, Time};
use std::collections::BTreeSet;
use std::sync::Arc;

/// in the order switches were added
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Debug)]
pub struct SwitchId(pub u32);

/// in the order they were added
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Debug)]
pub struct OcsId(pub u32);

/// the sending end of one direction of a link
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum PortOf {
    Switch(SwitchId, u32),
    Host(HostId, u32),
}

impl From<(SwitchId, u32)> for PortOf {
    fn from((switch, port): (SwitchId, u32)) -> PortOf {
        PortOf::Switch(switch, port)
    }
}

impl From<(HostId, u32)> for PortOf {
    fn from((host, port): (HostId, u32)) -> PortOf {
        PortOf::Host(host, port)
    }
}

/// `S`: the program every switch runs, none by default
pub struct Network<T: Transport, A: Application = Arrivals, S: Program<T::Header> = ()> {
    seed: u64,
    program: S,
    multipath: Multipath,
    buffer: Option<Buffer>,
    /// cut-through: bytes of a packet a switch waits for
    head: Option<u32>,
    /// per switch: its latency, then the far end of each port
    switches: Vec<(Duration, Vec<End>)>,
    /// per host: where its ports attach, its transport, its application
    hosts: Vec<(Vec<Address>, T, A)>,
    /// in the order made, which at each end is the order of its ports
    cables: Vec<Cable>,
    optical: Vec<Optical>,
    starts: Vec<(Time, usize, A::Input)>,
    /// time, switch, input of its program
    told: Vec<(Time, u32, S::Input)>,
    /// time, optical circuit switch, port, peer
    changes: Vec<(Time, u32, u32, Option<u32>)>,
    /// time, end, port, until, packets meanwhile
    downs: Vec<(Time, End, u32, Time, WhileDown)>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum End {
    Switch(u32),
    Host(usize),
    /// switch, port
    Ocs(u32, u32),
}

struct Optical {
    reconfiguration: Duration,
    ports: Vec<Lightpath>,
}

struct Lightpath {
    /// at its far end
    switch: u32,
    lock: Duration,
    /// connected to before the run
    peer: Option<u32>,
}

/// per direction, from the first end and then from the second: its link and its queues
struct Cable {
    ends: [End; 2],
    links: [Link; 2],
    queues: [Vec<Queue>; 2],
}

impl Cable {
    fn ways(&self) -> impl Iterator<Item = (End, End, &Link, &[Queue])> {
        let [a, b] = self.ends;
        let sides = [(a, b), (b, a)].into_iter().zip(&self.links);
        sides
            .zip(&self.queues)
            .map(|(((near, far), link), queues)| (near, far, link, &queues[..]))
    }
}

#[non_exhaustive]
pub struct Built<T: Transport, A: Application = Arrivals, S: Program<T::Header> = ()>
where
    T: Hears<<S as Program<<T as Transport>::Header>>::Message>,
{
    pub inputs: Inputs<Device<T, A, S>>,
    /// by switch number and port: the node that has the port. one for all ports of a switch
    /// where they share a buffer or a program
    pub switches: Vec<Vec<NodeId>>,
    /// by `HostId`
    pub hosts: Vec<NodeId>,
    /// by its number
    pub ocs: Vec<NodeId>,
    pub directory: Arc<Directory>,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum NetworkError {
    NoSuchSwitch(SwitchId),
    NoSuchHost(HostId),
    NoSuchOcs(OcsId),
    /// no such port, or a port connected to itself
    NoSuchPort(u32),
    /// a fat tree of switches of this many ports: half go up and half down
    FatTree(u32),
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
            NetworkError::NoSuchHost(host) => write!(f, "no host {}", host.0),
            NetworkError::NoSuchOcs(ocs) => write!(f, "no optical circuit switch {}", ocs.0),
            NetworkError::NoSuchPort(port) => {
                write!(f, "no port {port}, or port {port} joined to itself")
            }
            NetworkError::FatTree(ports) => {
                write!(
                    f,
                    "a fat tree of switches of {ports} ports, not an even number"
                )
            }
            NetworkError::Input(error) => error.fmt(f),
        }
    }
}

impl std::error::Error for NetworkError {}

/// purposes of the streams of a switch: the salt of its hash, and its program. ports use
/// their numbers
const SALT: u32 = u32::MAX;
const PROGRAM: u32 = u32::MAX - 1;

impl<T: Transport, A: Application> Network<T, A> {
    /// `seed` is the one source of its randomness
    pub fn new(seed: u64) -> Network<T, A> {
        Network::with_program(seed, ())
    }
}

impl<T: Transport, A: Application, S: Program<T::Header>> Network<T, A, S> {
    /// every switch runs a clone of `program`
    pub fn with_program(seed: u64, program: S) -> Network<T, A, S> {
        Network {
            seed,
            program,
            multipath: Multipath::Ecmp,
            buffer: None,
            head: None,
            switches: Vec::new(),
            hosts: Vec::new(),
            cables: Vec::new(),
            optical: Vec::new(),
            starts: Vec::new(),
            told: Vec::new(),
            changes: Vec::new(),
            downs: Vec::new(),
        }
    }

    /// ECMP unless told
    pub fn multipath(&mut self, multipath: Multipath) {
        self.multipath = multipath;
    }

    /// the queues of every switch share a buffer like this. without it each queue has its
    /// own size to itself
    pub fn buffer(&mut self, buffer: Buffer) {
        self.buffer = Some(buffer);
    }

    /// switches cut through: each acts on a packet once its first `bytes` have arrived, and
    /// its latency counts from there. with 0 that is first bit in to first bit out, as chip
    /// makers give it. every link into a switch must be as fast as the links out
    pub fn cut_through(&mut self, bytes: u32) {
        self.head = Some(bytes);
    }

    /// `latency`: from the last bit in to the egress queue
    pub fn switch(&mut self, latency: Duration) -> SwitchId {
        self.switches.push((latency, Vec::new()));
        SwitchId(self.switches.len() as u32 - 1)
    }

    /// `queues` at both ends. two links where the directions differ: from `a` to `b`,
    /// then back
    pub fn link(
        &mut self,
        a: SwitchId,
        b: SwitchId,
        link: impl Into<[Link; 2]>,
        queues: &[Queue],
    ) -> Result<(), NetworkError> {
        self.ports(a)?;
        self.ports(b)?;
        let (a, b) = (End::Switch(a.0), End::Switch(b.0));
        self.cable(a, b, link.into(), [queues.to_vec(), queues.to_vec()]);
        Ok(())
    }

    /// a host with its first port at the next port of `switch`. queues: of the switch's
    /// port, then of the host's. two links where the directions differ: to the host, then
    /// from it
    pub fn host(
        &mut self,
        switch: SwitchId,
        link: impl Into<[Link; 2]>,
        queues: (&[Queue], &[Queue]),
        transport: T,
        app: A,
    ) -> Result<HostId, NetworkError> {
        self.ports(switch)?;
        let host = HostId(self.hosts.len() as u32);
        self.hosts.push((Vec::new(), transport, app));
        self.attach(host, switch, link, queues)?;
        Ok(host)
    }

    /// one more port of `host`, on another plane: at the next port of `switch`. returns
    /// where it attaches. link and queues as for `host`
    pub fn attach(
        &mut self,
        host: HostId,
        switch: SwitchId,
        link: impl Into<[Link; 2]>,
        (down, up): (&[Queue], &[Queue]),
    ) -> Result<Address, NetworkError> {
        let address = Address {
            switch: switch.0,
            port: self.ports(switch)?,
        };
        let index = self.index(host)?;
        let ends = (End::Switch(address.switch), End::Host(index));
        self.cable(ends.0, ends.1, link.into(), [down.to_vec(), up.to_vec()]);
        self.hosts[index].0.push(address);
        Ok(address)
    }

    /// where port `port` of `host` attaches
    pub fn address(&self, host: HostId, port: u32) -> Option<Address> {
        let (addresses, ..) = self.hosts.get(host.0 as usize)?;
        addresses.get(port as usize).copied()
    }

    /// a circuit it makes is dark for `reconfiguration`
    pub fn ocs(&mut self, reconfiguration: Duration) -> OcsId {
        let ports = Vec::new();
        self.optical.push(Optical {
            reconfiguration,
            ports,
        });
        OcsId(self.optical.len() as u32 - 1)
    }

    /// connects `switch` to the next port of `ocs` and returns that port's number. `link`
    /// and `queues` are the switch's direction. its receiver needs `lock` once light
    /// returns
    pub fn fiber(
        &mut self,
        switch: SwitchId,
        ocs: OcsId,
        link: Link,
        queues: &[Queue],
        lock: Duration,
    ) -> Result<u32, NetworkError> {
        self.ports(switch)?;
        let ports = &mut self.optical(ocs)?.ports;
        let port = ports.len() as u32;
        ports.push(Lightpath {
            switch: switch.0,
            lock,
            peer: None,
        });
        let ends = (End::Switch(switch.0), End::Ocs(ocs.0, port));
        self.cable(ends.0, ends.1, [link; 2], [queues.to_vec(), Vec::new()]);
        Ok(port)
    }

    /// before the run. each port leaves the peer it had
    pub fn connect(&mut self, ocs: OcsId, a: u32, b: u32) -> Result<(), NetworkError> {
        let ports = &mut self.optical(ocs)?.ports;
        if a == b || a.max(b) as usize >= ports.len() {
            return Err(NetworkError::NoSuchPort(a.max(b)));
        }
        for port in [a, b] {
            if let Some(left) = ports[port as usize].peer.take() {
                ports[left as usize].peer = None;
            }
        }
        (ports[a as usize].peer, ports[b as usize].peer) = (Some(b), Some(a));
        Ok(())
    }

    /// at `time`, `ocs` connects `port` to `peer`, or to nothing. connected to `peer`
    /// already, the circuit stays lit
    pub fn reconfigure(
        &mut self,
        time: Time,
        ocs: OcsId,
        port: u32,
        peer: Option<u32>,
    ) -> Result<(), NetworkError> {
        let ports = self.optical(ocs)?.ports.len();
        let most = port.max(peer.unwrap_or(port));
        if peer == Some(port) || most as usize >= ports {
            return Err(NetworkError::NoSuchPort(most));
        }
        self.changes.push((time, ocs.0, port, peer));
        Ok(())
    }

    /// the link `port` sends on, for one that is not like the others
    pub fn link_from(&mut self, port: impl Into<PortOf>) -> Result<&mut Link, NetworkError> {
        let (end, port) = self.end(port.into())?;
        let sides =
            (self.cables.iter_mut()).flat_map(|cable| cable.ends.iter().zip(&mut cable.links));
        let mut from_here = sides.filter(|(near, _)| **near == end);
        let (_, link) = from_here.nth(port as usize).expect("each port has a cable");
        Ok(link)
    }

    /// at `time` the cable at `port` is cut, and what waits at its ends is lost. it is
    /// whole again at `until`
    pub fn cut(
        &mut self,
        time: Time,
        port: impl Into<PortOf>,
        until: Time,
    ) -> Result<(), NetworkError> {
        let port = port.into();
        self.link_down(time, port, until, WhileDown::Drop)?;
        match self.far(port) {
            Some(far) => self.link_down(time, far, until, WhileDown::Drop),
            None => Ok(()),
        }
    }

    /// every cable at `switch` is cut, as by a switch that fails. other switches find no
    /// way around: routes stay
    pub fn switch_down(
        &mut self,
        time: Time,
        switch: SwitchId,
        until: Time,
    ) -> Result<(), NetworkError> {
        (0..self.ports(switch)?).try_for_each(|port| self.cut(time, (switch, port), until))
    }

    /// the port at the other end of the cable. none at an optical circuit switch, which
    /// sends nothing of its own
    fn far(&self, port: PortOf) -> Option<PortOf> {
        let (near, port) = match port {
            PortOf::Host(host, port) => {
                let address = self.address(host, port)?;
                return Some(PortOf::Switch(SwitchId(address.switch), address.port));
            }
            PortOf::Switch(switch, port) => (switch.0, port as usize),
        };
        let (_, ports) = self.switches.get(near as usize)?;
        match *ports.get(port)? {
            End::Host(host) => {
                let here = Address {
                    switch: near,
                    port: port as u32,
                };
                let (addresses, ..) = &self.hosts[host];
                let port = addresses.iter().position(|address| *address == here)?;
                Some(PortOf::Host(HostId(host as u32), port as u32))
            }
            End::Switch(far) => {
                // cables between the same two switches are in one order at both
                let earlier = (ports[..port].iter()).filter(|end| **end == End::Switch(far));
                let back = (0..).zip(&self.switches[far as usize].1);
                let mut back = back.filter(|(_, end)| **end == End::Switch(near));
                let (port, _) = back.nth(earlier.count())?;
                Some(PortOf::Switch(SwitchId(far), port))
            }
            End::Ocs(..) => None,
        }
    }

    /// at `time` the link is down for what `port` sends, until `until`
    pub fn link_down(
        &mut self,
        time: Time,
        port: impl Into<PortOf>,
        until: Time,
        packets: WhileDown,
    ) -> Result<(), NetworkError> {
        let (end, port) = self.end(port.into())?;
        self.downs.push((time, end, port, until, packets));
        Ok(())
    }

    fn end(&self, port: PortOf) -> Result<(End, u32), NetworkError> {
        let (end, port, ports) = match port {
            PortOf::Switch(switch, port) => (End::Switch(switch.0), port, self.ports(switch)?),
            PortOf::Host(host, port) => {
                let host = self.index(host)?;
                (End::Host(host), port, self.hosts[host].0.len() as u32)
            }
        };
        match port < ports {
            true => Ok((end, port)),
            false => Err(NetworkError::NoSuchPort(port)),
        }
    }

    /// input event for the application of `host`
    pub fn start(&mut self, time: Time, host: HostId, input: A::Input) -> Result<(), NetworkError> {
        let host = self.index(host)?;
        self.starts.push((time, host, input));
        Ok(())
    }

    /// input event for the program of `switch`
    pub fn tell(
        &mut self,
        time: Time,
        switch: SwitchId,
        input: S::Input,
    ) -> Result<(), NetworkError> {
        self.ports(switch)?;
        self.told.push((time, switch.0, input));
        Ok(())
    }

    fn index(&self, host: HostId) -> Result<usize, NetworkError> {
        match (host.0 as usize) < self.hosts.len() {
            true => Ok(host.0 as usize),
            false => Err(NetworkError::NoSuchHost(host)),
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

    fn cable(&mut self, a: End, b: End, links: [Link; 2], queues: [Vec<Queue>; 2]) {
        for (near, far) in [(a, b), (b, a)] {
            if let End::Switch(switch) = near {
                self.switches[switch as usize].1.push(far);
            }
        }
        let ends = [a, b];
        self.cables.push(Cable {
            ends,
            links,
            queues,
        });
    }

    /// switch latency at `end`
    fn latency(&self, end: End) -> Duration {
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
                let peer = ports[port as usize].peer?;
                Some(ports[peer as usize].switch)
            }
        }
    }

    /// hops from every switch to `to`, `u32::MAX` where there is no path, and the switches
    /// that have one, nearest first
    fn reach(&self, to: usize) -> (Vec<u32>, Vec<usize>) {
        let mut hops = vec![u32::MAX; self.switches.len()];
        let mut reached = vec![to];
        hops[to] = 0;
        let mut next = 0;
        while let Some(switch) = reached.get(next).copied() {
            next += 1;
            for far in &self.switches[switch].1 {
                if let Some(beyond) = self.beyond(*far)
                    && hops[beyond as usize] == u32::MAX
                {
                    hops[beyond as usize] = hops[switch] + 1;
                    reached.push(beyond as usize);
                }
            }
        }
        (hops, reached)
    }

    /// the routes of every switch, what hosts know of them, and which ports of a switch the
    /// packets from each link leave at
    fn routes(&self) -> (Vec<Routes>, Directory, Leaves) {
        let count = self.switches.len();
        let attached: Vec<Vec<Address>> = (self.hosts.iter())
            .map(|(addresses, ..)| addresses.clone())
            .collect();
        let ports: Vec<u32> = (self.switches.iter())
            .map(|(_, ports)| ports.len() as u32)
            .collect();
        let mut directory = Directory::new(&attached, &ports, self.multipath);
        let mut drafts: Vec<_> = (0..count).map(|_| Draft::new(count)).collect();
        let mut leaves = Leaves {
            links: (ports.iter())
                .map(|ports| vec![Span::default(); *ports as usize])
                .collect(),
            hosts: vec![Span::default(); count],
        };
        let mut to_hosts = vec![Span::default(); count];
        for address in attached.iter().flatten() {
            to_hosts[address.switch as usize].join(Span(address.port, address.port + 1));
        }
        let edge: Vec<usize> = (0..count)
            .filter(|to| directory.is_edge(*to as u32))
            .collect();
        for to in edge {
            let (hops, reached) = self.reach(to);
            let mut shortest = vec![0u32; count];
            shortest[to] = 1;
            let nearer = |switch: usize, far: &End| {
                self.beyond(*far)
                    .filter(|next| hops[*next as usize].checked_add(1) == Some(hops[switch]))
            };
            for switch in reached.into_iter().skip(1) {
                let toward = (self.switches[switch].1.iter()).filter_map(|far| nearer(switch, far));
                shortest[switch] =
                    toward.fold(0, |sum, next| sum.saturating_add(shortest[next as usize]));
            }
            directory.set_paths(to as u32, &shortest);
            // only source routing looks behind the next hop
            let behind = |next: u32| match self.multipath {
                Multipath::Ecmp => 1,
                Multipath::SourceRouting => shortest[next as usize],
            };
            let next_hops = |switch: usize| {
                let ports = (0..).zip(&self.switches[switch].1);
                ports.filter_map(move |(port, far)| Some((port, nearer(switch, far)?)))
            };
            let mut spans = vec![Span::default(); count];
            for switch in 0..count {
                let hops: Vec<_> = next_hops(switch).collect();
                let ends = hops.first().zip(hops.last());
                spans[switch] =
                    ends.map_or(Span::default(), |(first, last)| Span(first.0, last.0 + 1));
                let hops = hops.into_iter().map(|(port, next)| (port, behind(next)));
                drafts[switch].set(to as u32, hops.collect());
            }
            spans[to] = to_hosts[to];
            for switch in 0..count {
                leaves.hosts[switch].join(spans[switch]);
                for (port, next) in next_hops(switch) {
                    leaves.links[switch][port as usize].join(spans[next as usize]);
                }
            }
        }
        let mut tables = BTreeSet::new();
        let routes = (0..).zip(drafts).map(|(switch, draft)| {
            let made = Arc::new(draft.done(switch));
            let table = tables.get(&made).cloned().unwrap_or(made);
            tables.insert(table.clone());
            let salt = Random::new(self.seed, switch, SALT).next();
            Routes::new(switch, self.multipath, salt, table)
        });
        (routes.collect(), directory, leaves)
    }

    /// nodes: switches by number, then hosts by `HostId`, then optical circuit switches
    /// by number. a switch is one node, or one for each of its ports where they share
    /// nothing
    pub fn build(self) -> Result<Built<T, A, S>, NetworkError>
    where
        T: Hears<<S as Program<<T as Transport>::Header>>::Message>,
    {
        let split = S::PORT_BY_PORT && self.buffer.is_none() && self.optical.is_empty();
        let (routes, directory, leaves) = self.routes();
        let directory = Arc::new(directory);
        let mut nodes = 0;
        let mut take = |count: usize| {
            nodes += count as u32;
            nodes - count as u32
        };
        let first: Vec<u32> = (self.switches.iter())
            .map(|(_, ports)| take(if split { ports.len() } else { 1 }))
            .collect();
        let switches: Vec<Vec<NodeId>> = (first.iter().zip(&self.switches))
            .map(|(first, (_, ports))| {
                let node = |port| NodeId(first + if split { port } else { 0 });
                (0..ports.len() as u32).map(node).collect()
            })
            .collect();
        let hosts = take(self.hosts.len());
        let circuits = take(self.optical.len());
        let node = |end: End, port: u32| match end {
            End::Switch(switch) => switches[switch as usize][port as usize],
            End::Host(host) => NodeId(hosts + host as u32),
            End::Ocs(ocs, _) => NodeId(circuits + ocs),
        };

        // per switch and then per host: its ports, each with what it leads to
        let mut ports: Vec<Vec<(PortIn<T, S>, Far)>> = Vec::new();
        ports.resize_with(self.switches.len() + self.hosts.len(), Vec::new);
        let mut fibers: Vec<Vec<Fiber>> = vec![Vec::new(); self.optical.len()];
        let mut edges: Vec<(NodeId, Nodes, Duration)> = Vec::new();
        for cable in &self.cables {
            for (near, far, link, queues) in cable.ways() {
                let link = Link {
                    delay: link.delay + self.latency(far),
                    ..*link
                };
                let unit = match near {
                    End::Switch(switch) => switch as usize,
                    End::Host(host) => self.switches.len() + host,
                    End::Ocs(ocs, port) => {
                        fibers[ocs as usize].push(Fiber {
                            speed: link.speed,
                            preamble: link.preamble,
                            delay: link.delay,
                            lock: self.optical[ocs as usize].ports[port as usize].lock,
                        });
                        edges.push((node(near, port), node(far, 0).into(), link.delay));
                        continue;
                    }
                };
                let number = ports[unit].len() as u32;
                let (beyond, to) = match far {
                    End::Switch(switch) if split => {
                        let span = match near {
                            End::Switch(near) => leaves.links[near as usize][number as usize],
                            _ => leaves.hosts[switch as usize],
                        };
                        let (first, count) = span.ports();
                        let routes = routes[switch as usize].clone();
                        let to = Nodes(node(far, first), count);
                        let beyond = Far::Ports {
                            routes,
                            first,
                            count,
                        };
                        (beyond, to)
                    }
                    _ => (Far::Node, node(far, 0).into()),
                };
                edges.push((node(near, number), to, link.delay));
                let random = Random::new(self.seed, unit as u32, number);
                let alone = split && matches!(near, End::Switch(_));
                let port = Port::new(if alone { 0 } else { number }, link, queues, random);
                let port = match (far, self.head) {
                    (End::Switch(_), Some(bytes)) => port.cut_through(bytes),
                    (End::Host(_), _) => port.facing_host(),
                    _ => port,
                };
                ports[unit].push((port, beyond));
            }
        }

        let mut inputs = Inputs::new();
        let mut ports = ports.into_iter();
        for (number, routes) in (0..).zip(&routes) {
            let ports = ports.next().unwrap_or_default();
            if split {
                for (number, (port, far)) in (0..).zip(ports) {
                    inputs.node(Device::SwitchPort(SwitchPort::new(number, port, far)))?;
                }
                continue;
            }
            let ports: Vec<_> = ports.into_iter().map(|(port, _)| port).collect();
            let made = Made {
                number,
                routes: routes.clone(),
                buffer: self
                    .buffer
                    .map(|buffer| Box::new(Shared::new(buffer, &ports))),
                random: Random::new(self.seed, number, PROGRAM),
                ports,
            };
            let switch = Switch::new(self.program.clone(), made);
            inputs.node(Device::Switch(switch))?;
        }
        let mut built = Vec::new();
        for (id, ((addresses, transport, app), ports)) in
            (0..).zip(self.hosts.into_iter().zip(ports))
        {
            let ports = addresses.into_iter().zip(ports);
            let ports = ports.map(|(address, (port, far))| (address, port, far));
            let stack = (transport, app);
            let host = Host::new(HostId(id), ports.collect(), stack, directory.clone());
            built.push(inputs.node(Device::Host(Box::new(host)))?);
        }
        let mut ocs = Vec::new();
        for (optical, fibers) in self.optical.iter().zip(fibers) {
            let joined = (0..)
                .zip(&optical.ports)
                .filter_map(|(a, port)| Some((a, port.peer?)));
            let made = joined
                .filter(|(a, b)| a < b)
                .fold(Ocs::new(optical.reconfiguration, fibers), |ocs, (a, b)| {
                    ocs.connected(a, b)
                });
            ocs.push(inputs.node(Device::Ocs(made))?);
        }
        // an edge each way per link, in the order the ports were numbered
        for (from, to, delay) in edges {
            inputs.edge(from, to, delay)?;
        }
        for (time, at, port, to) in self.changes {
            inputs.event(
                time,
                ocs[at as usize],
                Input::Reconfigure { port, peer: to },
            )?;
        }
        for (time, end, port, until, packets) in self.downs {
            let down = Input::LinkDown {
                port,
                until,
                packets,
            };
            inputs.event(time, node(end, port), down)?;
        }
        for (time, switch, input) in self.told {
            inputs.event(time, NodeId(first[switch as usize]), Input::Program(input))?;
        }
        // after the links: a host that starts as its link goes down finds it down
        for (time, host, start) in self.starts {
            inputs.event(time, built[host], Input::App(start))?;
        }
        Ok(Built {
            inputs,
            switches,
            hosts: built,
            ocs,
            directory,
        })
    }
}

/// the ports from the first up to the second, which is not one of them
#[derive(Clone, Copy, Default)]
struct Span(u32, u32);

impl Span {
    fn join(&mut self, other: Span) {
        *self = match (*self, other) {
            (Span(_, 0), some) | (some, Span(_, 0)) => some,
            (a, b) => Span(a.0.min(b.0), a.1.max(b.1)),
        };
    }

    /// the first and how many. no route leads through a link into an empty span, but an
    /// edge has to lead somewhere
    fn ports(self) -> (u32, u32) {
        (self.0, (self.1 - self.0).max(1))
    }
}

/// the ports of a switch that packets leave at which came in from one link. what comes
/// down in a tree goes on down, so the ports up are not among them and no cycle goes
/// through switches alone
struct Leaves {
    /// from port `p` of switch `s`, at the switch that leads to: `links[s][p]`
    links: Vec<Vec<Span>>,
    /// from the hosts of a switch
    hosts: Vec<Span>,
}
