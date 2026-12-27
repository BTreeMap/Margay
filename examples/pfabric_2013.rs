//! flow completion times under pFabric (Alizadeh et al., SIGCOMM 2013) on 144 hosts:
//!   cargo run --release --features mimalloc --example pfabric_2013 -- [workload=web-search] [load=600] [scheme=pfabric] [ms=100] [incast=N,BYTES] [host=2500] [window=15] [seed=1] [threads=1] [until=0] [flows=FILE] [write=FILE] [each=0]
//! flows of the workload, web-search or data-mining, arrive as a Poisson process at `load`
//! thousandths of the hosts' links for `ms` milliseconds, and all run to their end. with
//! `incast` N flows of BYTES go to one host at once in their place. `scheme` is pfabric,
//! dctcp, or ideal: a central scheduler that gives both ends of a flow to the one with the
//! least left (the paper's Algorithm 1). `host` is the delay in a host, in ns each time a
//! packet enters or leaves it, and `window` the most packets in flight, 0 for no limit.
//! prints which part of the packets that hosts sent was dropped at the last hop and before,
//! and when the last flow ended. then the flow completion time (FCT) over that of the flow
//! alone: the mean of all flows, the mean and the 99th percentile up to 100 kB, and the mean
//! above 10 MB. `until` ends the run after so many ms, 0 when all flows have ended, and the
//! numbers are of the flows that have. `each=1` first prints the FCT of each flow in ns, or 0. `write`
//! puts the flows into FILE and `flows` takes them from there, a line
//! `id seconds 0 0 packets 0 0 from to` per flow, as YAPS reads them

use margay::kernel::{Duration, Parallel, Time};
use margay::model::presets::pfabric_2013::{
    DATA_MINING, DCTCP, DCTCP_QUEUE, DELAYS, PFABRIC, QUEUE, SHAPE, SPEEDS, WEB_SEARCH,
};
use margay::model::tcp::{self, Algorithm, Config, Tcp};
use margay::model::workload::{Arrival, poisson};
use margay::model::{Flow, LeafSpine, Link, Multipath, Network, Queue, Record, Speed};
use std::error::Error;

type Fail = Box<dyn Error>;

const MSS: u64 = 1_460;
const HEADER: u64 = 40;

/// the FCT of a flow alone: its bytes at the host's speed, and then the last packet over the
/// other links and its ACK back
fn alone(flow: &Arrival, host: Duration) -> Duration {
    let (edge, core) = (Speed::gbps(SPEEDS.0), Speed::gbps(SPEEDS.1));
    let packets = flow.size.div_ceil(MSS);
    let last = flow.size - (packets - 1) * MSS + HEADER;
    // the last packet waits behind a full one where it is shorter
    let full = if packets > 1 { MSS + HEADER } else { last };
    let mut time = edge.time(flow.size + packets * HEADER + full) + edge.time(2 * HEADER);
    time = time + (DELAYS.0 + host) * 4;
    if flow.src / SHAPE.2 != flow.dst / SHAPE.2 {
        time = time + core.time(2 * full) + core.time(2 * HEADER) + DELAYS.0 * 4;
    }
    time
}

/// by flow. none if it has not ended
type Fcts = Vec<Option<Duration>>;

/// FCTs when at every moment the flows with the least left have both their hosts' links
fn ideal(flows: &[Arrival], host: Duration) -> Fcts {
    let edge = Speed::gbps(SPEEDS.0);
    let wire = |flow: &Arrival| edge.time(flow.size + flow.size.div_ceil(MSS) * HEADER);
    let mut fct = vec![None; flows.len()];
    // what is left of each flow, as time at full speed, and its number
    let mut active: Vec<(Duration, usize)> = Vec::new();
    let (mut now, mut next) = (Time::ZERO, 0);
    while next < flows.len() || !active.is_empty() {
        active.sort_unstable();
        let (mut sends, mut receives) = ([false; 144], [false; 144]);
        let mut running = Vec::new();
        for (place, (_, id)) in active.iter().enumerate() {
            let Arrival { src, dst, .. } = flows[*id];
            let (out, into) = (&mut sends[src as usize], &mut receives[dst as usize]);
            if !*out && !*into {
                (*out, *into) = (true, true);
                running.push(place);
            }
        }
        let ends = running.iter().map(|place| now + active[*place].0).min();
        let arrives = flows.get(next).map(|flow| flow.at);
        let then = ends
            .into_iter()
            .chain(arrives)
            .min()
            .expect("something is left");
        for place in running {
            active[place].0 = active[place].0 - (then - now);
        }
        now = then;
        active.retain(|(left, id)| {
            if *left == Duration::ZERO {
                let flow = &flows[*id];
                fct[*id] = Some((now - flow.at) + (alone(flow, host) - wire(flow)));
            }
            *left > Duration::ZERO
        });
        while let Some(flow) = flows.get(next).filter(|flow| flow.at <= now) {
            active.push((wire(flow), next));
            next += 1;
        }
    }
    fct
}

/// FCTs in a network under `config` with `queue` at every port, and how many percent of the
/// packets that hosts sent were dropped at the last hop and before it
fn simulate(
    flows: &[Arrival],
    (config, queue): (Config, Queue),
    host: Duration,
    (seed, threads, until): (u64, usize, Time),
) -> Result<(Fcts, (f64, f64)), Fail> {
    let link = |gbps, delay| Link::new(Speed::gbps(gbps), delay);
    let links = (
        Duration::ZERO,
        link(SPEEDS.0, DELAYS.0 + host),
        link(SPEEDS.1, DELAYS.0),
    );
    let mut network = Network::new(seed);
    network.multipath(Multipath::RoundRobin);
    let fabric = LeafSpine::new(&mut network, SHAPE, links, (&[queue], &[queue]), |_| {
        (Tcp::new(config, Algorithm::RENO), ())
    })?;
    for (id, flow) in (0..).zip(flows) {
        let Arrival { at, src, dst, size } = *flow;
        let dst = fabric.hosts[dst as usize];
        network.start(at, fabric.hosts[src as usize], Flow { dst, id, size })?;
    }
    let (inputs, _) = network.build()?;
    let mut run = Parallel::new(inputs, threads);
    let mut fcts = vec![None; flows.len()];
    let mut trace = Vec::new();
    run.run(until, &mut trace)?;
    for (_, _, record) in trace {
        if let Record::Transport(tcp::Record::Done { flow, fct, .. }) = record {
            fcts[flow as usize] = Some(fct);
        }
    }
    let (mut sent, mut dropped) = (0, (0, 0));
    for node in run.nodes() {
        for port in node.ports() {
            let counters = port.counters();
            if node.host().is_some() {
                sent += counters.packets;
            } else if port.faces_host() {
                dropped.0 += counters.dropped;
            } else {
                dropped.1 += counters.dropped;
            }
        }
    }
    eprintln!("{} events", run.events());
    let share = |dropped: u64| 100.0 * dropped as f64 / sent.max(1) as f64;
    Ok((fcts, (share(dropped.0), share(dropped.1))))
}

fn read(text: &str) -> Result<Vec<Arrival>, Fail> {
    let flow = |line: &str| -> Result<Arrival, Fail> {
        let fields: Vec<&str> = line.split_whitespace().collect();
        let [_, seconds, _, _, packets, _, _, src, dst] = fields[..] else {
            return Err(format!("not a flow: {line}").into());
        };
        Ok(Arrival {
            at: Time::from_ps((seconds.parse::<f64>()? * 1e12) as u64),
            src: src.parse()?,
            dst: dst.parse()?,
            size: packets.parse::<u64>()? * MSS,
        })
    };
    let mut flows: Vec<Arrival> = text.lines().map(flow).collect::<Result<_, _>>()?;
    // the ids of a host go up with time
    flows.sort_by_key(|flow| flow.at);
    Ok(flows)
}

fn main() -> Result<(), Fail> {
    let arguments: Vec<String> = std::env::args().skip(1).collect();
    let known = [
        "workload", "load", "scheme", "ms", "incast", "host", "window", "seed", "threads", "until",
        "flows", "write", "each",
    ];
    let mut given = Vec::new();
    for argument in &arguments {
        match argument
            .split_once('=')
            .filter(|(key, _)| known.contains(key))
        {
            Some(pair) => given.push(pair),
            None => return Err(format!("{argument}: not one of {}", known.join("=, ")).into()),
        }
    }
    let text = |name: &str| {
        given
            .iter()
            .find(|(key, _)| *key == name)
            .map(|(_, value)| *value)
    };
    let option = |name: &str, default: u64| text(name).map_or(Ok(default), str::parse);
    let host = Duration::from_ns(option("host", DELAYS.1.as_ps() / 1_000)?);
    let seed = option("seed", 1)?;
    let sizes = match text("workload").unwrap_or("web-search") {
        "web-search" => WEB_SEARCH,
        "data-mining" => DATA_MINING,
        other => return Err(format!("workload={other}: web-search or data-mining").into()),
    };
    let flows = match (text("flows"), text("incast")) {
        (Some(file), _) => read(&std::fs::read_to_string(file)?)?,
        (None, Some(incast)) => {
            let (count, bytes) = incast.split_once(',').ok_or("incast=N,BYTES")?;
            let (at, dst, size) = (Time::ZERO, 0, bytes.parse()?);
            let from = 1..=count.parse()?;
            from.map(|src| Arrival { at, src, dst, size }).collect()
        }
        (None, None) => {
            let until = Time::ZERO + Duration::from_ms(option("ms", 100)?);
            let rate = (SPEEDS.0 * 1_000_000_000, option("load", 600)? as u32);
            let mut flows = poisson(seed, SHAPE.0 * SHAPE.2, sizes, rate, until);
            for flow in &mut flows {
                flow.size = flow.size.div_ceil(MSS) * MSS;
            }
            flows
        }
    };
    if let Some(file) = text("write") {
        let lines = flows.iter().enumerate().map(|(id, flow)| {
            let Arrival { at, src, dst, size } = flow;
            let seconds = format!(
                "{}.{:012}",
                at.as_ps() / 1_000_000_000_000,
                at.as_ps() % 1_000_000_000_000
            );
            format!("{id} {seconds} 0 0 {} 0 0 {src} {dst}\n", size / MSS)
        });
        std::fs::write(file, lines.collect::<String>())?;
    }
    let window = |config: Config| -> Result<Config, Fail> {
        let least = config.receive_window.unwrap_or(0);
        let window = option("window", least.into())? as u32;
        Ok(Config {
            receive_window: Some(window).filter(|window| *window > 0),
            ..config
        })
    };
    let until = match option("until", 0)? {
        0 => Time::MAX,
        ms => Time::ZERO + Duration::from_ms(ms),
    };
    let run = (seed, option("threads", 1)? as usize, until);
    let (fcts, dropped) = match text("scheme").unwrap_or("pfabric") {
        "pfabric" => simulate(&flows, (window(PFABRIC)?, QUEUE), host, run)?,
        "dctcp" => simulate(&flows, (window(DCTCP)?, DCTCP_QUEUE), host, run)?,
        "ideal" => (ideal(&flows, host), (0.0, 0.0)),
        other => return Err(format!("scheme={other}: pfabric, dctcp or ideal").into()),
    };
    if option("each", 0)? > 0 {
        for (id, fct) in fcts.iter().enumerate() {
            println!("{id} {}", fct.map_or(0, |fct| fct.as_ps() / 1_000));
        }
    }
    let ended: Vec<(&Arrival, Duration)> = (flows.iter().zip(&fcts))
        .filter_map(|(flow, fct)| Some((flow, (*fct)?)))
        .collect();
    let of = format!("{} of {} flows completed", ended.len(), flows.len());
    if until == Time::MAX && ended.len() < flows.len() {
        return Err(of.into());
    }
    println!(
        "dropped {:.2}% at the last hop and {:.2}% before",
        dropped.0, dropped.1
    );
    let Some(last) = ended.iter().map(|(flow, fct)| flow.at + *fct).max() else {
        println!("{of}");
        return Ok(());
    };
    let slowdown = |least: u64, most: u64| {
        let mut slowdowns: Vec<f64> = (ended.iter())
            .filter(|(flow, _)| flow.size > least && flow.size <= most)
            .map(|(flow, fct)| fct.as_ps() as f64 / alone(flow, host).as_ps() as f64)
            .collect();
        slowdowns.sort_by(f64::total_cmp);
        slowdowns
    };
    // of none it is NaN
    let mean = |values: &[f64]| values.iter().sum::<f64>() / values.len() as f64;
    let (all, small, large) = (
        slowdown(0, u64::MAX),
        slowdown(0, 100_000),
        slowdown(10_000_000, u64::MAX),
    );
    let tail = small
        .get(small.len() * 99 / 100)
        .copied()
        .unwrap_or(f64::NAN);
    println!(
        "{of}, the last at {:.3} ms, normalized FCT: mean {:.3}, up to 100 kB mean {:.3} and 99th {tail:.3}, above 10 MB mean {:.3}",
        last.as_ps() as f64 / 1e9,
        mean(&all),
        mean(&small),
        mean(&large)
    );
    Ok(())
}
