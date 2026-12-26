//! a network from a topology and the name of a transport

use crate::caller::{Caller, Command, Desk, Shared, lock};
use margay::kernel::{Duration, Inputs, Node, NodeId, Parallel, Time};
use margay::model::presets::hpcc_2019 as hpcc_preset;
use margay::model::presets::ns3_datacenter_4dd55d8::{
    ACK, HEADER, MSS, TELEMETRY, TELEMETRY_ACK, TIMESTAMP,
};
use margay::model::presets::{ue_1_1, uet_htsim_65ea315 as uet_preset};
use margay::model::program::telemetry::Telemetry;
use margay::model::roce::control::{FixedRate, RateControl};
use margay::model::roce::{Config, dcqcn, dctcp, hpcc, timely};
use margay::model::{
    Cable, HostId, Input, Link, LossModel, Marking, Network, NodeMap, Queue, Random, Rate, Roce,
    Speed, Topology, Trimming, Uet,
};
use std::error::Error;

type Fail = Box<dyn Error>;

/// a run, whatever its transport
pub trait Running {
    fn run(&mut self) -> Result<(), Fail>;
    /// at the earliest time an input event can still have
    fn input(&mut self, host: u32, command: Command) -> Result<(), String>;
    fn now(&self) -> Time;
}

struct Run<N: Node> {
    run: Parallel<N>,
    /// by place
    hosts: Vec<NodeId>,
}

impl<N, S> Running for Run<N>
where
    N: Node<Input = Input<Command, S>> + Send,
    N::Message: Send,
    N::Timer: Send,
    N::Input: Send,
    N::Record: Send,
{
    fn run(&mut self) -> Result<(), Fail> {
        Ok(self.run.run(Time::MAX, &mut ())?)
    }

    fn input(&mut self, host: u32, command: Command) -> Result<(), String> {
        let node = self.hosts.get(host as usize);
        let node = node.ok_or_else(|| format!("no host {host}"))?;
        let time = match self.run.events() {
            0 => Time::ZERO,
            _ => self.run.now() + Duration::from_ps(1),
        };
        let done = self.run.event(time, *node, Input::App(command));
        done.map_err(|error| error.to_string())
    }

    fn now(&self) -> Time {
        self.run.now()
    }
}

/// the run, where the two sides meet, and how many hosts there are
type Made = (Box<dyn Running>, Shared, u32);

/// what `build` has made, with the host of each node of the topology that is one
fn made<N>(inputs: Inputs<N>, nodes: &NodeMap, hosts: Vec<Option<HostId>>, desk: Shared) -> Made
where
    Run<N>: Running,
    N: Node + 'static,
{
    let hosts: Vec<HostId> = hosts.into_iter().flatten().collect();
    let count = hosts.len() as u32;
    let run = Run {
        run: Parallel::new(inputs, 1),
        hosts: hosts
            .iter()
            .map(|host| nodes.hosts[host.0 as usize])
            .collect(),
    };
    lock(&desk).set_hosts(hosts);
    (Box::new(run), desk, count)
}

/// a network that could not be built: whatever is asked of it fails for the same reason
struct Failed(String);

impl Running for Failed {
    fn run(&mut self) -> Result<(), Fail> {
        Err(self.0.clone().into())
    }

    fn input(&mut self, _: u32, _: Command) -> Result<(), String> {
        Err(self.0.clone())
    }

    fn now(&self) -> Time {
        Time::ZERO
    }
}

pub fn none(error: &Fail) -> Made {
    (Box::new(Failed(error.to_string())), Desk::new(), 0)
}

pub fn new(topology: &str, transport: &str, seed: u64) -> Result<Made, Fail> {
    let topology = Topology::read(topology).map_err(|error| format!("topology, {error}"))?;
    let speeds = topology.cables.iter().map(|cable| cable.gbps);
    let nic = speeds.min().ok_or("a topology without cables")?;
    let line = Rate::gbps(nic);
    let acks_first = |header, reschedule| hpcc_preset::roce(header, ACK, reschedule, true);
    let marking: fn(u64) -> Marking = hpcc_preset::marking;
    match transport {
        "ue-1.1" => uet(&topology, nic, seed),
        "rocev2" => {
            let transport = (acks_first(HEADER, false), FixedRate(line));
            roce(&topology, nic, transport, marking, seed)
        }
        "dcqcn" => {
            let control = dcqcn::Dcqcn::new(hpcc_preset::dcqcn(line));
            let transport = (acks_first(HEADER, false), control);
            roce(&topology, nic, transport, marking, seed)
        }
        "timely" => {
            let control = timely::Timely::new(hpcc_preset::timely(line));
            let transport = (acks_first(HEADER + TIMESTAMP, false), control);
            roce(&topology, nic, transport, marking, seed)
        }
        "hpcc" => {
            let control = hpcc::Hpcc::new(hpcc_preset::hpcc(line, base_rtt(&topology, MSS, 0)?));
            let config = hpcc_preset::roce(HEADER + TELEMETRY, TELEMETRY_ACK, true, false);
            roce(&topology, nic, (config, control), marking, seed)
        }
        "dctcp" => {
            let control = dctcp::Dctcp::new(hpcc_preset::dctcp(line, base_rtt(&topology, MSS, 0)?));
            let config = hpcc_preset::roce(HEADER, ACK, false, false);
            roce(
                &topology,
                nic,
                (config, control),
                hpcc_preset::dctcp_marking,
                seed,
            )
        }
        other => Err(format!("no transport {other}").into()),
    }
}

/// the longest of a packet of `there` bytes and an answer of `back` between two hosts
fn base_rtt(topology: &Topology, there: u32, back: u32) -> Result<Duration, Fail> {
    let hosts = || {
        (0u32..)
            .zip(&topology.switches)
            .filter(|(_, switch)| !**switch)
    };
    // a path from each host for each kind of first cable would do. this does with one per host
    let longest = hosts().flat_map(|(from, _)| {
        let paths = topology.paths(from);
        let ends = hosts().filter_map(move |(to, _)| paths[to as usize]);
        ends.map(|path| path.time(there.into()) + path.time(back.into()))
            .max()
    });
    Ok(longest.max().ok_or("a topology without hosts")?)
}

/// the delays in the file count what a switch and a wire take besides the bytes
fn link(cable: &Cable) -> Link {
    Link {
        speed: Speed::gbps(cable.gbps),
        preamble: 0,
        ifg: 0,
        delay: cable.delay,
        loss: LossModel::None,
    }
}

fn roce<C: RateControl + Send + 'static>(
    topology: &Topology,
    nic: u64,
    (config, control): (Config, C),
    marking: fn(u64) -> Marking,
    seed: u64,
) -> Result<Made, Fail>
where
    C::Telemetry: Send,
{
    let mut network = Network::with_program(seed, Telemetry);
    network.buffer(hpcc_preset::buffer(nic));
    let wire = |cable: &Cable| {
        let data = Queue {
            marking: Some(marking(cable.gbps)),
            ..Queue::new(u64::MAX)
        };
        let queues = vec![Queue::new(u64::MAX), data];
        (link(cable), queues.clone(), queues)
    };
    let desk = Desk::new();
    let hosts = topology.build(&mut network, wire, |_| {
        (Roce::new(config, control.clone()), Caller::new(&desk))
    })?;
    let (inputs, nodes) = network.build()?;
    Ok(made(inputs, &nodes, hosts, desk))
}

/// packets, queues and NSCC as uet-htsim has them. queues trim
fn uet(topology: &Topology, nic: u64, seed: u64) -> Result<Made, Fail> {
    let packet = uet_preset::MSS + uet_preset::HEADER;
    let base_rtt = base_rtt(topology, packet, uet_preset::HEADER)?;
    let bdp = |gbps| ue_1_1::bdp(Speed::gbps(gbps), base_rtt).next_multiple_of(packet.into());
    let wire = |cable: &Cable| {
        let bdp = bdp(cable.gbps);
        let trimming = Trimming {
            bytes: uet_preset::HEADER,
            class: 0,
            newest: true,
            last_hop: true,
        };
        let data = Queue {
            marking: Some(ue_1_1::marking(bdp)),
            trimming: Some(trimming),
            ..Queue::new(bdp)
        };
        let own = vec![Queue::new(u64::MAX); 2];
        (link(cable), vec![Queue::new(2 * bdp), data], own)
    };
    let config = uet_preset::uet(Speed::gbps(nic), base_rtt, bdp(nic), true);
    let desk = Desk::new();
    let mut network = Network::new(seed);
    let hosts = topology.build(&mut network, wire, |node| {
        let random = Random::new(seed, node, 0);
        (Uet::new(config, random), Caller::new(&desk))
    })?;
    let (inputs, nodes) = network.build()?;
    Ok(made(inputs, &nodes, hosts, desk))
}
