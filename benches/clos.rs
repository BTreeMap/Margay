//! cost per packet-hop: a two-tier network at 800 Gb/s, as many spines as hosts
//! per leaf. every host sends one message to a host half the network away,
//! each frame on its own path. a packet-hop is one frame over one link.
//! each size on the sequential executor, then in parts on one thread and on two

// the one place that may read the wall clock
#![allow(clippy::disallowed_methods)]

use margay::kernel::{Duration, Parallel, Sequential, Time};
use margay::model::{Burst, Class, Device, Line, Loss, Message, Network};
use std::time::Instant;

const HOST: Line = Line {
    byte: Duration::from_ps(10),
    preamble: 8,
    gap: 12,
    reach: Duration::from_ns(10),
    loss: Loss::None,
};
const TRUNK: Line = Line {
    reach: Duration::from_ns(250),
    ..HOST
};
const INSIDE: Duration = Duration::from_ns(250);
const CLASSES: [Class; 2] = [
    Class {
        limit: 1 << 20,
        mark: None,
        trim: None,
    },
    Class {
        limit: 1 << 30,
        mark: None,
        trim: None,
    },
];
/// 4 KiB of payload and 64 bytes of headers
const FRAME: u32 = 4_160;

/// nanoseconds it takes
fn timed(run: impl FnOnce()) -> f64 {
    let start = Instant::now();
    run();
    start.elapsed().as_nanos() as f64
}

/// frames each port sent
fn hops<'a>(nodes: impl Iterator<Item = &'a Device<Burst>>) -> u64 {
    let ports = nodes.flat_map(|node| match (node.host(), node.switch()) {
        (Some(host), _) => vec![host.port().counts()],
        (_, Some(switch)) => switch.ports().iter().map(|port| port.counts()).collect(),
        _ => vec![],
    });
    ports.map(|counts| counts.frames).sum()
}

/// what one run gave
struct Ran {
    /// nanoseconds
    took: f64,
    parts: usize,
    hops: u64,
    events: u64,
    end: Time,
}

/// `threads` of none: the sequential executor
fn once(leaves: u32, each: u32, frames: u64, threads: Option<usize>) -> Ran {
    let mut network = Network::new(1);
    let spines: Vec<_> = (0..each).map(|_| network.switch(INSIDE)).collect();
    let mut hosts = Vec::new();
    for _ in 0..leaves {
        let leaf = network.switch(INSIDE);
        for spine in &spines {
            network.trunk(leaf, *spine, TRUNK, &CLASSES).unwrap();
        }
        for _ in 0..each {
            let burst = Burst::new(FRAME, 64, 1, true);
            let host = network.host(leaf, HOST, (&CLASSES, &CLASSES), burst);
            hosts.push(host.unwrap());
        }
    }
    for (from, to) in hosts.iter().zip(hosts.iter().cycle().skip(hosts.len() / 2)) {
        let message = Message {
            to: *to,
            flow: 0,
            bytes: frames * 4_096,
        };
        network.start(Time::ZERO, *from, message).unwrap();
    }
    let inputs = network.build().unwrap().inputs;
    let ran = match threads {
        None => {
            let mut run = Sequential::new(inputs);
            let took = timed(|| run.run(Time::MAX, &mut ()).unwrap());
            let (hops, events, end) = (hops(run.nodes()), run.delivered(), run.now());
            Ran {
                took,
                parts: 1,
                hops,
                events,
                end,
            }
        }
        Some(threads) => {
            let mut run = Parallel::new(inputs, threads);
            let took = timed(|| run.run(Time::MAX, &mut ()).unwrap());
            let (hops, events, end) = (hops(run.nodes()), run.delivered(), run.now());
            Ran {
                took,
                parts: run.parts(),
                hops,
                events,
                end,
            }
        }
    };
    assert_eq!(
        ran.hops,
        4 * frames * hosts.len() as u64,
        "every frame over four links"
    );
    ran
}

/// the fastest of three runs: the machine is shared
fn measure(leaves: u32, each: u32, frames: u64, threads: Option<usize>) {
    let runs = [(); 3].map(|()| once(leaves, each, frames, threads));
    let ran = runs
        .iter()
        .min_by(|a, b| a.took.total_cmp(&b.took))
        .expect("three runs");
    let threads = threads.map_or("-".to_string(), |threads| threads.to_string());
    println!(
        "{:>6} {:>8} {:>6} {threads:>7} {:>11} {:>10.2} {:>7.1} {:>8.1} {:>12.0}",
        leaves * each,
        leaves + each,
        ran.parts,
        ran.hops,
        ran.events as f64 / ran.hops as f64,
        ran.took / ran.hops as f64,
        ran.took / ran.events as f64,
        ran.end.as_ps() as f64 / 1e6,
    );
}

fn refuse() -> ! {
    eprintln!("clos: want no numbers, or LEAVES EACH FRAMES [THREADS]");
    std::process::exit(2)
}

/// the numbers on the command line. cargo adds `--bench`: such words are passed over
fn sizes() -> Vec<u64> {
    let words = std::env::args()
        .skip(1)
        .filter(|word| !word.starts_with("--"));
    words
        .map(|word| word.parse().unwrap_or_else(|_| refuse()))
        .collect()
}

fn main() {
    // one run of one size, on that many threads if a fourth number says so: for a tool that
    // counts instructions, or to time two builds in turn
    let sizes = sizes();
    if let [leaves, each, frames, ref threads @ ..] = sizes[..]
        && threads.len() < 2
    {
        let threads = threads.first().map(|threads| *threads as usize);
        let ran = once(leaves as u32, each as u32, frames, threads);
        let each = ran.took / ran.hops as f64;
        return println!(
            "{} packet-hops, {} events, {each:.1} ns per packet-hop",
            ran.hops, ran.events
        );
    }
    if !sizes.is_empty() {
        refuse();
    }
    println!(
        "{:>6} {:>8} {:>6} {:>7} {:>11} {:>10} {:>7} {:>8} {:>12}",
        "hosts",
        "switches",
        "parts",
        "threads",
        "packet-hops",
        "events/hop",
        "ns/hop",
        "ns/event",
        "us simulated"
    );
    for (leaves, each, frames) in [(16, 16, 20_000), (64, 32, 2_500), (128, 64, 600)] {
        for threads in [None, Some(1), Some(2)] {
            measure(leaves, each, frames, threads);
        }
    }
}
