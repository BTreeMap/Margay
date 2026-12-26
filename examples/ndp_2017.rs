//! NDP on a fat tree, with htsim's numbers and htsim's connection matrices:
//!   cargo run --release --example ndp_2017 -- 4 perm_16n_16c_2MB.cm [seed=1] [gbps=100] [queue=15] [window=15] [threads=0]
//! prints when each flow was acknowledged in full, as htsim's htsim_ndp does.
//! `threads=0` is the sequential executor; any other number gives the same lines

use margay::kernel::{Duration, Parallel, Sequential, Time};
use margay::model::presets::csg_htsim_841d9e7;
use margay::model::{
    Arrivals, Device, FatTree, Flow, Link, Loss, Multipath, Ndp, Network, Queue, Random, Record,
    Speed, Trim, ndp,
};
use std::error::Error;

/// 1 us a link, no IFG between packets, no switch latency: htsim's defaults
fn link(gbps: u64) -> Link {
    Link {
        speed: Speed::gbps(gbps),
        preamble: 0,
        ifg: 0,
        delay: Duration::from_us(1),
        loss: Loss::None,
    }
}

/// `packets` of data that may be trimmed, twice that of headers
fn switch(packets: u64) -> [Queue; 2] {
    let trim = Some(Trim {
        bytes: 64,
        class: 0,
        newest: true,
        last_hop: false,
    });
    [
        Queue {
            size: 2 * packets * 9_000,
            marking: None,
            trim: None,
        },
        Queue {
            size: packets * 9_000,
            marking: None,
            trim,
        },
    ]
}

const HOST: [Queue; 2] = [Queue {
    size: u64::MAX,
    marking: None,
    trim: None,
}; 2];

/// packets the switches trimmed, and packets they dropped
fn lost<'a>(nodes: impl Iterator<Item = &'a Device<Ndp>>) -> (u64, u64) {
    let ports = nodes
        .filter_map(Device::switch)
        .flat_map(|switch| switch.ports());
    ports.fold((0, 0), |(trimmed, dropped), port| {
        let counters = port.counters();
        (trimmed + counters.trimmed, dropped + counters.dropped)
    })
}

fn main() -> Result<(), Box<dyn Error>> {
    let args: Vec<String> = std::env::args().collect();
    let [_, k, matrix, rest @ ..] = &args[..] else {
        return Err(
            "usage: ndp_2017 <k> <connection matrix> [seed=1] [gbps=100] [queue=15] \
                    [window=15] [threads=0]"
                .into(),
        );
    };
    let option = |name: &str, default: u64| {
        let given = rest
            .iter()
            .find_map(|word| word.strip_prefix(name)?.strip_prefix('='));
        given.map_or(Ok(default), str::parse)
    };
    let (seed, link) = (option("seed", 1)?, link(option("gbps", 100)?));
    let mut network = Network::new(seed);
    network.multipath(Multipath::SourceRouting);
    let config = ndp::Config {
        initial_window: option("window", 15)? as u32,
        ..csg_htsim_841d9e7::ndp(link.speed)
    };
    let host = |number| (Ndp::new(config, Random::new(seed, number, 0)), Arrivals);
    let queues = switch(option("queue", 15)?);
    let tree = FatTree::new(
        &mut network,
        k.parse()?,
        (Duration::ZERO, link),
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
            dst: tree.hosts[to as usize],
            id: flows.len() as u32,
            size: after("size").ok_or("no size")?.parse()?,
        };
        let start = Time::ZERO + Duration::from_ps((start * 1e6) as u64);
        network.start(start, tree.hosts[from as usize], flow)?;
        flows.push((from, to));
    }

    let inputs = network.build()?.inputs;
    let mut trace = Vec::new();
    let ((trimmed, dropped), events, checksum) = match option("threads", 0)? {
        0 => {
            let mut run = Sequential::with_checksum(inputs);
            run.run(Time::MAX, &mut trace)?;
            (lost(run.nodes()), run.delivered(), run.checksum())
        }
        threads => {
            let mut run = Parallel::with_checksum(inputs, threads as usize);
            run.run(Time::MAX, &mut trace)?;
            (lost(run.nodes()), run.delivered(), run.checksum())
        }
    };
    for (time, _, record) in &trace {
        if let Record::Transport(ndp::Done {
            flow,
            retransmits: again,
            ..
        }) = record
        {
            let (from, to) = flows[*flow as usize];
            let micros = time.as_ps() as f64 / 1e6;
            println!("ndp::Flow ndp_{from}_{to} finished at {micros:.3} sent again {again}");
        }
    }
    let checksum = checksum.ok_or("no checksum")?;
    println!(
        "flows {} trimmed {trimmed} dropped {dropped} events {events} checksum {checksum}",
        flows.len()
    );
    Ok(())
}
