//! the input files of the HPCC authors' simulator (Li et al., SIGCOMM 2019), and of those
//! made from it:
//!   cargo run --release --example hpcc_2019 -- TOPOLOGY FLOWS ALGORITHM [until=20000] [seed=1] [threads=1] [ack=0]
//!   cargo run --release --example hpcc_2019 -- TOPOLOGY flows [load=50] [us=2000] [seed=1]
//! TOPOLOGY and FLOWS are in the format of its `mix/fat.txt` and `mix/flow.txt`. ALGORITHM
//! is hpcc, dcqcn, timely or dctcp, with the settings of its `run.py`. `ack=1` puts the ACKs
//! of DCQCN and TIMELY in the class of data, as switches there do. runs until `until`
//! microseconds and prints a line for each flow that ended, as its `fct.txt` has them:
//! source, destination, size, start and FCT in nanoseconds, and the least FCT there can be.
//! the second form prints FLOWS: web search sizes arriving as a Poisson process for `us`
//! microseconds from 100 on, at `load` percent of each host's link

use margay::kernel::{Duration, Parallel, Time};
use margay::model::Rate;
use margay::model::presets::hpcc_2019 as preset;
use margay::model::presets::ns3_datacenter_4dd55d8::{
    ACK, HEADER, MSS, TELEMETRY, TELEMETRY_ACK, TIMESTAMP,
};
use margay::model::program::telemetry::Telemetry;
use margay::model::roce::control::RateControl;
use margay::model::roce::{self, Config, dcqcn, dctcp, hpcc, timely};
use margay::model::workload::{self, Arrival};
use margay::model::{
    Arrivals, Flow, HostId, Link, Loss, Marking, Network, Queue, Record, Roce, Speed, SwitchId,
};
use std::collections::BTreeMap;
use std::error::Error;

type Fail = Box<dyn Error>;

/// a cable of the topology: two nodes, its speed in Gb/s, its delay
struct Cable {
    ends: [usize; 2],
    gbps: u64,
    delay: Duration,
}

struct Topology {
    /// per node: it is a switch
    switch: Vec<bool>,
    cables: Vec<Cable>,
}

/// first line: nodes, switches, cables. a later version has a number more before the cables
fn topology(text: &str) -> Result<Topology, Fail> {
    let mut lines = text.lines();
    let first: Vec<usize> = numbers(lines.next())?;
    let (nodes, cables) = match first[..] {
        [nodes, _, cables] | [nodes, _, _, cables] => (nodes, cables),
        _ => return Err("the first line of a topology has 3 or 4 numbers".into()),
    };
    let mut switch = vec![false; nodes];
    for number in numbers::<usize>(lines.next())? {
        *switch.get_mut(number).ok_or("no such node")? = true;
    }
    let cable = |line: &str| -> Result<Cable, Fail> {
        let words: Vec<&str> = line.split_whitespace().collect();
        let [a, b, speed, delay, ..] = words[..] else {
            return Err(format!("not a cable: {line}").into());
        };
        // 100Gbps, or 25000000000.0
        let gbps = match speed.strip_suffix("Gbps") {
            Some(gbps) => gbps.parse()?,
            None => (speed.parse::<f64>()? / 1e9) as u64,
        };
        let delay = match (delay.strip_suffix("ns"), delay.strip_suffix("us")) {
            (Some(ns), _) => Duration::from_ns(ns.parse()?),
            (_, Some(us)) => Duration::from_us(us.parse()?),
            _ => return Err(format!("not a delay: {delay}").into()),
        };
        let ends = [a.parse()?, b.parse()?];
        Ok(Cable { ends, gbps, delay })
    };
    let cables = lines.take(cables).map(cable).collect::<Result<_, _>>()?;
    Ok(Topology { switch, cables })
}

fn numbers<N: std::str::FromStr>(line: Option<&str>) -> Result<Vec<N>, Fail>
where
    N::Err: Error + 'static,
{
    let words = line.ok_or("the file ends too soon")?.split_whitespace();
    Ok(words.map(str::parse).collect::<Result<_, _>>()?)
}

/// source, destination, bytes, start in nanoseconds
fn flows(text: &str) -> Result<Vec<(usize, usize, u64, u64)>, Fail> {
    let flow = |line: &str| -> Result<_, Fail> {
        let words: Vec<&str> = line.split_whitespace().collect();
        let [from, to, _, _, size, start] = words[..] else {
            return Err(format!("not a flow: {line}").into());
        };
        let start = (start.parse::<f64>()? * 1e9).round() as u64;
        Ok((from.parse()?, to.parse()?, size.parse()?, start))
    };
    text.lines()
        .skip(1)
        .filter(|line| !line.trim().is_empty())
        .map(flow)
        .collect()
}

impl Topology {
    /// per node: one-way delay from `from` on a path of the fewest cables, the time a full
    /// payload takes on each of its cables in turn, and the least speed
    fn reach(&self, from: usize) -> Vec<Option<(Duration, Duration, u64)>> {
        let mut to = vec![None; self.switch.len()];
        to[from] = Some((Duration::ZERO, Duration::ZERO, u64::MAX));
        let mut next = vec![from];
        while !next.is_empty() {
            let mut after = Vec::new();
            for node in next {
                let (delay, sent, gbps) = to[node].expect("reached");
                for cable in &self.cables {
                    let [a, b] = cable.ends;
                    let far = if a == node {
                        b
                    } else if b == node {
                        a
                    } else {
                        continue;
                    };
                    if to[far].is_none() {
                        let one = Speed::gbps(cable.gbps).time(MSS.into());
                        to[far] = Some((delay + cable.delay, sent + one, gbps.min(cable.gbps)));
                        if self.switch[far] {
                            after.push(far);
                        }
                    }
                }
            }
            next = after;
        }
        to
    }
}

fn run<C: RateControl + Send>(
    (topology, flows): (&Topology, &[(usize, usize, u64, u64)]),
    (config, control): (Config, C),
    marking: fn(u64) -> Marking,
    (until, seed, threads): (Time, u64, usize),
) -> Result<(), Fail>
where
    C::Telemetry: Send,
{
    let mut network = Network::with_program(seed, Telemetry);
    let nic = topology
        .cables
        .iter()
        .map(|cable| cable.gbps)
        .min()
        .ok_or("no cables")?;
    network.buffer(preset::buffer(nic));
    let mut switches: BTreeMap<usize, SwitchId> = BTreeMap::new();
    for (node, _) in topology
        .switch
        .iter()
        .enumerate()
        .filter(|(_, switch)| **switch)
    {
        switches.insert(node, network.switch(Duration::ZERO));
    }
    let queues = |gbps| {
        [
            Queue::new(u64::MAX),
            Queue {
                marking: Some(marking(gbps)),
                ..Queue::new(u64::MAX)
            },
        ]
    };
    let mut hosts: BTreeMap<usize, HostId> = BTreeMap::new();
    for Cable {
        ends: [a, b],
        gbps,
        delay,
    } in &topology.cables
    {
        let link = Link {
            speed: Speed::gbps(*gbps),
            preamble: 0,
            ifg: 0,
            delay: *delay,
            loss: Loss::None,
        };
        let queues = queues(*gbps);
        match (switches.get(a), switches.get(b)) {
            (Some(a), Some(b)) => network.link(*a, *b, link, &queues)?,
            (Some(switch), None) | (None, Some(switch)) => {
                let node = if topology.switch[*a] { b } else { a };
                let transport = Roce::new(config, control.clone());
                let host = network.host(*switch, link, (&queues, &queues), transport, Arrivals)?;
                hosts.insert(*node, host);
            }
            (None, None) => return Err("a cable between two hosts".into()),
        }
    }
    let host = |node: &usize| hosts.get(node).copied().ok_or(format!("{node} is no host"));
    let mut started = Vec::new();
    for (id, (from, to, size, start)) in (0..).zip(flows) {
        let flow = Flow {
            dst: host(to)?,
            id,
            size: *size,
        };
        network.start(Time::ZERO + Duration::from_ns(*start), host(from)?, flow)?;
        started.push((*from, *to, *size, *start));
    }
    let inputs = network.build()?.inputs;
    let mut trace = Vec::new();
    Parallel::new(inputs, threads).run(until, &mut trace)?;
    let mut reach: BTreeMap<usize, Vec<_>> = BTreeMap::new();
    for (_, _, record) in trace {
        let Record::Transport(roce::Record::Done {
            flow, size, fct, ..
        }) = record
        else {
            continue;
        };
        let (from, to, _, start) = started[flow as usize];
        let there = reach.entry(from).or_insert_with(|| topology.reach(from))[to];
        let (delay, sent, gbps) = there.ok_or("no path")?;
        // the round trip of one packet, and every byte with its headers on the slowest link
        let bytes = size + size.div_ceil(MSS.into()) * u64::from(HEADER);
        let least = delay.times(2) + sent + Speed::gbps(gbps).time(bytes);
        println!(
            "{from} {to} {size} {start} {} {}",
            fct.as_ps() / 1_000,
            least.as_ps() / 1_000
        );
    }
    Ok(())
}

/// writes flows in the format it reads
fn generate(topology: &Topology, nic: u64, (load, us, seed): (u64, u64, u64)) {
    let hosts: Vec<usize> = (0..topology.switch.len())
        .filter(|node| !topology.switch[*node])
        .collect();
    let until = Time::ZERO + Duration::from_us(us);
    let link = (nic * 1_000_000_000, load as u32 * 10);
    let flows = workload::poisson(seed, hosts.len() as u32, preset::WEB_SEARCH, link, until);
    println!("{}", flows.len());
    for Arrival { at, src, dst, size } in flows {
        let (from, to) = (hosts[src as usize], hosts[dst as usize]);
        // a priority group and a port, which margay does not read
        println!(
            "{from} {to} 3 100 {size} {:.9}",
            at.as_ps() as f64 / 1e12 + 1e-4
        );
    }
}

fn main() -> Result<(), Fail> {
    let args: Vec<String> = std::env::args().collect();
    let [_, cables, given, rest @ ..] = &args[..] else {
        return Err("usage: hpcc_2019 <topology> <flows> <algorithm> [until=20000] [seed=1] [threads=1] [ack=0], \
                    or <topology> flows [load=50] [us=2000] [seed=1]".into());
    };
    let option = |name: &str, default: u64| {
        let word = |word: &'_ String| Some(word.strip_prefix(name)?.strip_prefix('=')?.to_owned());
        (rest.iter().find_map(word)).map_or(Ok(default), |word| word.parse())
    };
    let acks_first = option("ack", 0)? == 0;
    let topology = topology(&std::fs::read_to_string(cables)?)?;
    let nic = topology
        .cables
        .iter()
        .map(|cable| cable.gbps)
        .min()
        .ok_or("no cables")?;
    if given == "flows" {
        generate(
            &topology,
            nic,
            (
                option("load", 50)?,
                option("us", 2_000)?,
                option("seed", 1)?,
            ),
        );
        return Ok(());
    }
    let algorithm = rest.first().ok_or("which algorithm?")?;
    let flows = flows(&std::fs::read_to_string(given)?)?;
    let how = (
        Time::ZERO + Duration::from_us(option("until", 20_000)?),
        option("seed", 1)?,
        option("threads", 1)? as usize,
    );
    // the longest round trip between two hosts, as that simulator works it out
    let first = topology
        .switch
        .iter()
        .position(|switch| !switch)
        .ok_or("no host")?;
    let far = topology.reach(first).into_iter().zip(&topology.switch);
    let rtts = far
        .filter(|(_, switch)| !**switch)
        .filter_map(|(there, _)| there.map(|(delay, sent, _)| delay.times(2) + sent));
    let base_rtt = rtts.max().ok_or("no path")?;
    let (line, with) = (Rate::gbps(nic), (&topology, &flows[..]));
    match algorithm.as_str() {
        "hpcc" => {
            let config = preset::roce(HEADER + TELEMETRY, TELEMETRY_ACK, true, false);
            let control = hpcc::Hpcc::new(preset::hpcc(line, base_rtt));
            run(with, (config, control), preset::marking, how)
        }
        "dcqcn" => {
            let config = preset::roce(HEADER, ACK, false, acks_first);
            run(
                with,
                (config, dcqcn::Dcqcn::new(preset::dcqcn(line))),
                preset::marking,
                how,
            )
        }
        "timely" => {
            let config = preset::roce(HEADER + TIMESTAMP, ACK, false, acks_first);
            run(
                with,
                (config, timely::Timely::new(preset::timely(line))),
                preset::marking,
                how,
            )
        }
        "dctcp" => {
            let config = preset::roce(HEADER, ACK, false, false);
            let control = dctcp::Dctcp::new(preset::dctcp(line, base_rtt));
            run(with, (config, control), preset::dctcp_marking, how)
        }
        other => Err(format!("no algorithm {other}").into()),
    }
}
