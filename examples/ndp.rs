//! NDP on a fat tree, with htsim's numbers and htsim's connection matrices:
//!   cargo run --release --example ndp -- 4 perm_16n_16c_2MB.cm [seed=1] [gbps=100] [queue=15] [window=15]
//! prints when each flow was acknowledged in full, as htsim's htsim_ndp does

use margay::kernel::{Duration, Sequential, Time};
use margay::model::{
    Among, Class, Device, Done, FatTree, Flow, Line, Ndp, NdpConfig, Network, Random, Record, Trim,
};
use std::error::Error;

/// 1 us a link, no gap between frames, nothing inside a switch: htsim's defaults
fn line(gbps: u64) -> Line {
    Line {
        byte: Duration::from_ps(8_000 / gbps),
        preamble: 0,
        gap: 0,
        reach: Duration::from_us(1),
    }
}

/// `packets` of data that may be trimmed, twice that of headers
fn switch(packets: u64) -> [Class; 2] {
    let trim = Some(Trim {
        bytes: 64,
        class: 0,
        newest: true,
    });
    [
        Class {
            limit: 2 * packets * 9_000,
            mark: None,
            trim: None,
        },
        Class {
            limit: packets * 9_000,
            mark: None,
            trim,
        },
    ]
}

const HOST: [Class; 2] = [Class {
    limit: u64::MAX,
    mark: None,
    trim: None,
}; 2];

fn main() -> Result<(), Box<dyn Error>> {
    let args: Vec<String> = std::env::args().collect();
    let [_, k, matrix, rest @ ..] = &args[..] else {
        return Err(
            "usage: ndp <k> <connection matrix> [seed=1] [gbps=100] [queue=15] [window=15]".into(),
        );
    };
    let option = |name: &str, default: u64| {
        let given = rest
            .iter()
            .find_map(|word| word.strip_prefix(name)?.strip_prefix('='));
        given.map_or(Ok(default), str::parse)
    };
    let (seed, line) = (option("seed", 1)?, line(option("gbps", 100)?));
    let mut network = Network::new(seed);
    network.among(Among::Digit);
    let config = NdpConfig {
        window: option("window", 15)? as u32,
        ..NdpConfig::htsim(line.byte)
    };
    let host = |number| Ndp::new(config, Random::new(seed, number, 0));
    let queues = switch(option("queue", 15)?);
    let tree = FatTree::new(
        &mut network,
        k.parse()?,
        (Duration::ZERO, line),
        (&queues, &HOST),
        host,
    )?;

    // lines of htsim's format: "7->5 id 1 start 0 size 2000000", start in microseconds
    let mut flows = Vec::new();
    for line in std::fs::read_to_string(matrix)?
        .lines()
        .filter(|line| line.contains("->"))
    {
        let words: Vec<&str> = line.split_whitespace().collect();
        let (from, to) = words[0].split_once("->").ok_or("a flow is from->to")?;
        let after = |name| {
            words
                .iter()
                .position(|word| *word == name)
                .map(|at| words[at + 1])
        };
        let (from, to): (u32, u32) = (from.parse()?, to.parse()?);
        let start: f64 = after("start").ok_or("no start")?.parse()?;
        let flow = Flow {
            to: tree.hosts[to as usize],
            id: flows.len() as u32,
            bytes: after("size").ok_or("no size")?.parse()?,
            paths: tree.paths(from, to),
        };
        let start = Time::ZERO + Duration::from_ps((start * 1e6) as u64);
        network.start(start, tree.hosts[from as usize], flow)?;
        flows.push((from, to));
    }

    let built = network.build()?;
    let mut run = Sequential::with_digest(built.inputs);
    let mut trace = Vec::new();
    run.run(Time::MAX, &mut trace)?;
    for (time, _, record) in &trace {
        if let Record::Transport(Done { flow, again, .. }) = record {
            let (from, to) = flows[*flow as usize];
            let micros = time.as_ps() as f64 / 1e6;
            println!("Flow ndp_{from}_{to} finished at {micros:.3} sent again {again}");
        }
    }
    let ports = run
        .nodes()
        .iter()
        .filter_map(Device::switch)
        .flat_map(|switch| switch.ports());
    let (trimmed, dropped) = ports.fold((0, 0), |(trimmed, dropped), port| {
        (
            trimmed + port.counts().trimmed,
            dropped + port.counts().dropped,
        )
    });
    let events = run.delivered();
    let digest = run.digest().ok_or("no digest")?;
    println!(
        "flows {} trimmed {trimmed} dropped {dropped} events {events} digest {digest}",
        flows.len()
    );
    Ok(())
}
