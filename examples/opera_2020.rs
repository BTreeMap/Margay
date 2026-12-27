//! web search flows over Opera (Mellette et al., NSDI 2020, figure 9): racks joined by
//! rotor switches, NDP on the paths that the circuits of the moment make:
//!   cargo run --release --features mimalloc --example opera_2020 -- TOPOLOGY FLOWS [until=100] [window=20] [paths=0] [seed=1] [threads=1]
//! TOPOLOGY and FLOWS are files of the authors' simulator, `topologies/dynexp_*.txt` and
//! `Figure9_websearch/opera/traffic_gen/*.htsim`. `paths=1`: every packet takes the path
//! that the topology file names for its racks. without it the network works out all
//! shortest paths over the circuits of the moment, and packets are sprayed over them. runs
//! until `until` milliseconds and prints a line for each flow that ended, as that simulator
//! does: source, destination, bytes, FCT and start in milliseconds

use margay::kernel::{Duration, Parallel, Time};
use margay::model::presets::opera_sim_c098613 as preset;
use margay::model::program::PacketOf;
use margay::model::program::scheduled::RoutingSchedule;
use margay::model::{
    Asic, Flow, HostId, Link, Loss, Ndp, Network, Program, Queue, Random, Record, RotorSchedule,
    SwitchId, ndp,
};
use std::convert::Infallible;
use std::error::Error;
use std::io::{BufRead, BufReader};
use std::sync::Arc;

type Fail = Box<dyn Error>;

/// of a host, with the least delay there can be
const LINK: Link = Link::new(preset::SPEED, Duration::from_ps(1));
/// a circuit switch is halfway between two racks
const FIBER: Link = Link {
    delay: Duration::from_ps(preset::HOP.as_ps() / 2),
    ..LINK
};
const HOST: [Queue; 2] = [Queue::new(u64::MAX); 2];

fn numbers<N: std::str::FromStr>(line: &str) -> Result<Vec<N>, Fail>
where
    N::Err: Error + 'static,
{
    Ok(line
        .split_whitespace()
        .map(str::parse)
        .collect::<Result<_, _>>()?)
}

struct Topology {
    hosts: usize,
    racks: usize,
    rotors: usize,
    /// a third of the slices: each ends with the reconfiguration of one rotor
    period: Duration,
    /// per slice, rack and rotor: the rack at the other end, or -1
    circuits: Vec<Vec<i32>>,
    labels: Labels,
}

/// the paths of the topology file
#[derive(Clone)]
struct Labels {
    period: Duration,
    racks: u32,
    /// per period, source rack and destination rack: the ports on the way
    ports: Arc<Vec<Vec<u8>>>,
}

/// the program of every rack switch
#[derive(Clone, Default)]
struct Routing {
    schedule: Arc<RoutingSchedule>,
    /// in place of the schedule
    labels: Option<Labels>,
}

/// written by the first switch, which counts as hop 0
#[derive(Clone, Hash)]
struct Way {
    /// time slice, or place in `Labels::ports`
    route: u32,
    hop: u8,
}

impl<H> Program<H> for Routing {
    type Shim = Option<Way>;
    type Message = Infallible;
    type Timer = Infallible;
    type Input = Infallible;
    type Record = Infallible;
    type Egress = ();

    fn packet<X: Asic<H, Self>>(&mut self, _: u32, mut packet: PacketOf<H, Self>, asic: &mut X) {
        let (here, now, dst) = (asic.switch(), asic.now(), packet.dst);
        if dst.switch == here {
            asic.send(dst.port, packet);
            return;
        }
        let Some((_, shim)) = packet.header.transport() else {
            return;
        };
        let Some(labels) = &self.labels else {
            let first = || Way {
                route: self.schedule.slice(now),
                hop: 0,
            };
            let slice = shim.get_or_insert_with(first).route;
            match self.schedule.port(slice, here, &mut packet) {
                Some(port) => {
                    asic.send(port, packet);
                }
                None => asic.unroutable(packet),
            }
            return;
        };
        let way = shim.get_or_insert_with(|| {
            let periods = labels.ports.len() as u64 / u64::from(labels.racks).pow(2);
            let period = now.as_ps() / labels.period.as_ps() % periods;
            Way {
                route: (period as u32 * labels.racks + here) * labels.racks + dst.switch,
                hop: 0,
            }
        });
        let port = labels.ports[way.route as usize][usize::from(way.hop)];
        way.hop += 1;
        asic.send(port.into(), packet);
    }
}

fn topology(path: &str) -> Result<Topology, Fail> {
    let mut lines = BufReader::new(std::fs::File::open(path)?).lines();
    let mut line = || {
        lines
            .next()
            .ok_or("the topology ends too soon")?
            .map_err(Fail::from)
    };
    let [hosts, _, rotors, racks] = numbers::<usize>(&line()?)?[..] else {
        return Err("want hosts, downlinks, uplinks and racks".into());
    };
    let [slices, epsilon, delta, dark] = numbers::<u64>(&line()?)?[..] else {
        return Err("want the number of slices and three times".into());
    };
    let guard = Duration::from_ps(epsilon + delta);
    if (guard, Duration::from_ps(dark)) != (preset::GUARD, preset::RECONFIGURATION) {
        return Err("a schedule with other times than the preset's".into());
    }
    let circuits = (0..slices).map(|_| numbers::<i32>(&line()?));
    let circuits = circuits.collect::<Result<_, _>>()?;
    let period = guard + preset::RECONFIGURATION;
    let mut ports = vec![Vec::new(); slices as usize / 3 * racks * racks];
    let mut slice = 0;
    for line in lines {
        match numbers::<usize>(&line?)?[..] {
            [] => {}
            [next] => slice = next,
            // the three slices of a period have the same paths
            [from, to, ref path @ ..] if slice % 3 == 0 => {
                let path = path.iter().map(|port| *port as u8);
                ports[(slice / 3 * racks + from) * racks + to] = path.collect();
            }
            _ => {}
        }
    }
    Ok(Topology {
        hosts,
        racks,
        rotors,
        period,
        circuits,
        labels: Labels {
            period,
            racks: racks as u32,
            ports: Arc::new(ports),
        },
    })
}

impl Topology {
    /// the matchings of one rotor. it reconfigures at the end of every period in which the
    /// third slice has no circuit for it
    fn rotation(&self, rotor: usize) -> Result<RotorSchedule, Fail> {
        let periods = self.circuits.len() / 3;
        let row = |slice: usize| (0..self.racks).map(move |rack| (slice, rack));
        let at = |(slice, rack): (usize, usize)| self.circuits[slice][rack * self.rotors + rotor];
        let ends: Vec<usize> = (0..periods)
            .filter(|period| row(3 * period + 2).all(|rack| at(rack) < 0))
            .collect();
        let every = periods / ends.len().max(1);
        let first = *ends.first().ok_or("a rotor that never turns")?;
        if (0..)
            .zip(&ends)
            .any(|(nth, end)| *end != first + nth * every)
        {
            return Err("a rotor that does not turn at even times".into());
        }
        let matching = |nth: usize| {
            // the first holds until the first turn, and each other from the period after one
            let period = (first + 1 + nth * every + periods - every) % periods;
            let peers = row(3 * period).map(|(slice, rack)| {
                let peer = at((slice, rack));
                // a rack that would face itself has no circuit
                (peer >= 0 && peer as usize != rack).then_some(peer as u32)
            });
            peers.collect()
        };
        Ok(RotorSchedule {
            first: Time::ZERO + self.period.times(first as u64) + preset::GUARD,
            slot: self.period.times(every as u64),
            matchings: (0..ends.len()).map(matching).collect(),
        })
    }
}

fn main() -> Result<(), Fail> {
    let args: Vec<String> = std::env::args().collect();
    let [_, circuits, flows, rest @ ..] = &args[..] else {
        return Err(
            "usage: opera_2020 <topology> <flows> [until=100] [window=20] [paths=0] [seed=1] \
             [threads=1]"
                .into(),
        );
    };
    let option = |name: &str, default: u64| {
        let word = |word: &'_ String| Some(word.strip_prefix(name)?.strip_prefix('=')?.to_owned());
        (rest.iter().find_map(word)).map_or(Ok(default), |word| word.parse())
    };
    let topology = topology(circuits)?;
    let how = How {
        until: Time::ZERO + Duration::from_ms(option("until", 100)?),
        window: option("window", 20)? as u32,
        seed: option("seed", 1)?,
        threads: option("threads", 1)? as usize,
    };
    let labels = (option("paths", 0)? != 0).then(|| topology.labels.clone());
    run(&topology, flows, how, labels)
}

struct How {
    until: Time,
    window: u32,
    seed: u64,
    threads: usize,
}

fn run(topology: &Topology, flows: &str, how: How, labels: Option<Labels>) -> Result<(), Fail> {
    let mut network = Network::with_program(how.seed, Routing::default());
    network.min_packet(preset::ndp(0).header);
    let racks: Vec<SwitchId> = (0..topology.racks)
        .map(|_| network.switch(Duration::ZERO))
        .collect();
    let mut hosts = Vec::new();
    for number in 0..topology.hosts {
        let rack = racks[number / (topology.hosts / topology.racks)];
        let random = Random::new(how.seed, number as u32, 0);
        let ndp = Ndp::new(preset::ndp(how.window), random);
        hosts.push(network.host(rack, LINK, (&preset::QUEUES, &HOST), ndp, ())?);
    }
    for rotor in 0..topology.rotors {
        let ocs = network.ocs(preset::RECONFIGURATION);
        for rack in &racks {
            network.fiber(*rack, ocs, FIBER, &preset::QUEUES, Duration::ZERO)?;
        }
        network.rotate(ocs, topology.rotation(rotor)?)?;
    }
    let schedule = Arc::new(network.routing_schedule(preset::GUARD)?);
    network.program(Routing { schedule, labels });

    let text = std::fs::read_to_string(flows)?;
    let flow = |line: &str| -> Result<[u64; 4], Fail> {
        let flow = numbers(line)?;
        flow.try_into()
            .map_err(|_| format!("not a flow: {line}").into())
    };
    let lines = text.lines().filter(|line| !line.trim().is_empty());
    let mut flows: Vec<_> = lines.map(flow).collect::<Result<_, _>>()?;
    // the ids of a host go up with time
    flows.sort_by_key(|[.., start]| *start);
    let mut started = Vec::new();
    for [from, to, size, start] in flows {
        let at = Time::ZERO + Duration::from_ns(start);
        if at > how.until {
            continue;
        }
        let flow = Flow {
            dst: HostId(to as u32),
            id: started.len() as u32,
            size,
        };
        network.start(at, hosts[from as usize], flow)?;
        started.push((from, to, size, at));
    }
    let (inputs, _) = network.build()?;
    let mut run = Parallel::new(inputs, how.threads);
    let mut trace = Vec::new();
    run.run(how.until, &mut trace)?;
    let (mut ended, mut lost) = (0, 0);
    for (_, _, record) in trace {
        match record {
            Record::Transport(ndp::Done { flow, fct, .. }) => {
                let (from, to, size, at) = started[flow as usize];
                let ms = |ps: u64| ps as f64 / 1e9;
                let (fct, at) = (ms(fct.as_ps()), ms(at.as_ps()));
                println!("FCT {from} {to} {size} {fct:.6} {at:.6}");
                ended += 1;
            }
            Record::Loss(Loss::Trimmed { .. }) => {}
            Record::Loss(_) => lost += 1,
            _ => {}
        }
    }
    let (flows, events) = (started.len(), run.events());
    eprintln!("{ended} of {flows} flows completed, {lost} packets lost, {events} events");
    Ok(())
}
