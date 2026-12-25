//! puts a network together: switches, hosts, links, and the routes that follow

use super::frame::Address;
use super::host::{Host, Transport};
use super::port::{Class, Line, Port};
use super::random::Random;
use super::switch::{Among, Switch};
use super::{Device, Signal};
use crate::kernel::{Duration, InputError, Inputs, NodeId, Time};
use std::collections::{BTreeMap, VecDeque};

/// number of a switch, in the order switches were added
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Debug)]
pub struct SwitchId(pub u32);

/// a network being described
pub struct Network<T: Transport> {
    seed: u64,
    among: Among,
    /// bytes of a frame a switch waits for, if not all
    head: Option<u32>,
    /// per switch: time inside it, then the far end of each port
    switches: Vec<(Duration, Vec<End>)>,
    hosts: Vec<(Address, T)>,
    /// in the order made, which at each end is the order of its ports
    links: Vec<Link>,
    starts: Vec<(Time, usize, T::Start)>,
}

#[derive(Clone, Copy)]
enum End {
    Switch(u32),
    Host(usize),
}

/// two ends, and the line and the queues of each way: from the first end, then from the
/// second
struct Link {
    ends: [End; 2],
    lines: [Line; 2],
    classes: [Vec<Class>; 2],
}

impl Link {
    /// each way: its sending end, its far end, its line, its queues
    fn ways(&self) -> impl Iterator<Item = (End, End, &Line, &[Class])> {
        let [a, b] = self.ends;
        let sides = [(a, b), (b, a)].into_iter().zip(&self.lines);
        sides
            .zip(&self.classes)
            .map(|(((near, far), line), classes)| (near, far, line, &classes[..]))
    }
}

/// a network ready to run
pub struct Built<T: Transport> {
    /// what the kernel starts from
    pub inputs: Inputs<Device<T>>,
    /// node of each switch, by its number
    pub switches: Vec<NodeId>,
    /// node of each host, in the order hosts were added
    pub hosts: Vec<NodeId>,
}

/// a description the builder refuses
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum NetworkError {
    /// no switch has this number
    NoSuchSwitch(SwitchId),
    /// no host has this address
    NoSuchHost(Address),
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
            links: Vec::new(),
            starts: Vec::new(),
        }
    }

    /// how its switches choose among equal paths. by hash unless told
    pub fn among(&mut self, among: Among) {
        self.among = among;
    }

    /// switches cut through: each acts on a frame once its first `bytes` have arrived, and
    /// its time inside counts from there. with 0 that time is first bit in to first bit out,
    /// as chip makers give it. every line into a switch must be as fast as the lines out
    pub fn cut_through(&mut self, bytes: u32) {
        self.head = Some(bytes);
    }

    /// adds a switch that takes `inside` from the last bit in to the queue
    pub fn switch(&mut self, inside: Duration) -> SwitchId {
        self.switches.push((inside, Vec::new()));
        SwitchId(self.switches.len() as u32 - 1)
    }

    /// links two switches. `line.reach` is the cable, `classes` the queues at both ends.
    /// two lines where the ways differ: from `a` to `b`, then back
    pub fn trunk(
        &mut self,
        a: SwitchId,
        b: SwitchId,
        line: impl Into<[Line; 2]>,
        classes: &[Class],
    ) -> Result<(), NetworkError> {
        self.ports(a)?;
        self.ports(b)?;
        let (a, b) = (End::Switch(a.0), End::Switch(b.0));
        self.link(a, b, line.into(), [classes.to_vec(), classes.to_vec()]);
        Ok(())
    }

    /// adds a host at `switch`. `line.reach` is the cable. queues: of the switch's port, of
    /// the host's. two lines where the ways differ: to the host, then from it
    pub fn host(
        &mut self,
        switch: SwitchId,
        line: impl Into<[Line; 2]>,
        (down, up): (&[Class], &[Class]),
        transport: T,
    ) -> Result<Address, NetworkError> {
        let address = Address {
            switch: switch.0,
            port: self.ports(switch)?,
        };
        let ends = (End::Switch(address.switch), End::Host(self.hosts.len()));
        self.link(ends.0, ends.1, line.into(), [down.to_vec(), up.to_vec()]);
        self.hosts.push((address, transport));
        Ok(address)
    }

    /// adds an input event for the transport of `host`
    pub fn start(
        &mut self,
        time: Time,
        host: Address,
        start: T::Start,
    ) -> Result<(), NetworkError> {
        let far = self
            .switches
            .get(host.switch as usize)
            .and_then(|(_, ports)| ports.get(host.port as usize));
        let Some(End::Host(index)) = far else {
            return Err(NetworkError::NoSuchHost(host));
        };
        self.starts.push((time, *index, start));
        Ok(())
    }

    fn ports(&self, switch: SwitchId) -> Result<u32, NetworkError> {
        let (_, ports) = self
            .switches
            .get(switch.0 as usize)
            .ok_or(NetworkError::NoSuchSwitch(switch))?;
        Ok(ports.len() as u32)
    }

    fn link(&mut self, a: End, b: End, lines: [Line; 2], classes: [Vec<Class>; 2]) {
        for (near, far) in [(a, b), (b, a)] {
            if let End::Switch(switch) = near {
                self.switches[switch as usize].1.push(far);
            }
        }
        let ends = [a, b];
        self.links.push(Link {
            ends,
            lines,
            classes,
        });
    }

    /// time a frame takes at `end` before it is queued
    fn inside(&self, end: End) -> Duration {
        match end {
            End::Switch(switch) => self.switches[switch as usize].0,
            End::Host(_) => Duration::ZERO,
        }
    }

    /// hops from every switch to `to`, `u32::MAX` where there is no path
    fn hops(&self, to: usize) -> Vec<u32> {
        let mut hops = vec![u32::MAX; self.switches.len()];
        let mut reached = VecDeque::from([to]);
        hops[to] = 0;
        while let Some(switch) = reached.pop_front() {
            for far in &self.switches[switch].1 {
                if let End::Switch(next) = far
                    && hops[*next as usize] == u32::MAX
                {
                    hops[*next as usize] = hops[switch] + 1;
                    reached.push_back(*next as usize);
                }
            }
        }
        hops
    }

    /// nodes: switches by number, then hosts in the order added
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
                let nearer = |far: &End| matches!(far, End::Switch(next) if hops[*next as usize].checked_add(1) == Some(hops[switch]));
                let first: Vec<u32> = (0..)
                    .zip(ports)
                    .filter(|(_, far)| nearer(far))
                    .map(|(port, _)| port)
                    .collect();
                let known = paths[switch].len() as u32;
                route[switch][to] = *paths[switch].entry(first).or_insert(known);
            }
        }
        // nodes are numbered as below: switches, then hosts
        let node = |end: End| match end {
            End::Switch(switch) => NodeId(switch),
            End::Host(host) => NodeId(count as u32 + host as u32),
        };
        let mut ports: Vec<Vec<Port<T::Header>>> =
            (0..count + self.hosts.len()).map(|_| Vec::new()).collect();
        for link in &self.links {
            for (near, far, line, classes) in link.ways() {
                let (node, line) = (
                    node(near),
                    Line {
                        reach: line.reach + self.inside(far),
                        ..*line
                    },
                );
                let made = &mut ports[node.0 as usize];
                let number = made.len() as u32;
                let port = Port::new(
                    number,
                    line,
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
        // an edge each way per link, in the order the ports were numbered
        for link in &self.links {
            for (near, far, line, _) in link.ways() {
                let reach = line.reach
                    + match far {
                        End::Switch(switch) => self.switches[switch as usize].0,
                        End::Host(_) => Duration::ZERO,
                    };
                inputs.edge(node(near), node(far), reach)?;
            }
        }
        for (time, host, start) in self.starts {
            inputs.event(time, hosts[host], Signal::Start(start))?;
        }
        Ok(Built {
            inputs,
            switches,
            hosts,
        })
    }
}
