//! cost per packet-hop: a two-tier network at 800 Gb/s, as many spines as hosts
//! per leaf. every host sends one message to a host half the network away,
//! each frame on its own path. a packet-hop is one frame over one link

// the one place that may read the wall clock
#![allow(clippy::disallowed_methods)]

use margay::kernel::{Duration, Sequential, Time};
use margay::model::{Burst, Class, Line, Message, Network};
use std::time::Instant;

const HOST: Line = Line {
    byte: Duration::from_ps(10),
    preamble: 8,
    gap: 12,
    reach: Duration::from_ns(10),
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

fn measure(leaves: u32, each: u32, frames: u64, digest: bool) {
    let mut network = Network::new(1);
    let spines: Vec<_> = (0..each).map(|_| network.switch(INSIDE)).collect();
    let mut hosts = Vec::new();
    for _ in 0..leaves {
        let leaf = network.switch(INSIDE);
        for spine in &spines {
            network.trunk(leaf, *spine, TRUNK, &CLASSES).unwrap();
        }
        for _ in 0..each {
            hosts.push(
                network
                    .host(
                        leaf,
                        HOST,
                        (&CLASSES, &CLASSES),
                        Burst::new(FRAME, 64, 1, true),
                    )
                    .unwrap(),
            );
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
    let mut run = match digest {
        true => Sequential::with_digest(inputs),
        false => Sequential::new(inputs),
    };
    let start = Instant::now();
    run.run(Time::MAX, &mut ()).unwrap();
    let took = start.elapsed().as_nanos() as f64;
    let ports = run
        .nodes()
        .iter()
        .flat_map(|node| match (node.host(), node.switch()) {
            (Some(host), _) => vec![host.port().counts()],
            (_, Some(switch)) => switch.ports().iter().map(|port| port.counts()).collect(),
            _ => vec![],
        });
    let hops: u64 = ports.map(|counts| counts.frames).sum();
    assert_eq!(
        hops,
        4 * frames * hosts.len() as u64,
        "every frame over four links"
    );
    let (events, simulated) = (run.delivered(), run.now().as_ps() as f64 / 1e6);
    let digest = if digest { "yes" } else { "no" };
    println!(
        "{:>6} {:>7} {digest:>7} {hops:>11} {:>11.2} {:>8.1} {:>8.1} {simulated:>10.0}",
        hosts.len(),
        leaves + each,
        events as f64 / hops as f64,
        took / hops as f64,
        took / events as f64,
    );
}

fn main() {
    println!(
        "{:>6} {:>7} {:>7} {:>11} {:>11} {:>8} {:>8} {:>10}",
        "hosts",
        "switches",
        "digest",
        "packet-hops",
        "events/hop",
        "ns/hop",
        "ns/event",
        "us simulated"
    );
    measure(16, 16, 20_000, false);
    measure(64, 32, 2_500, false);
    measure(128, 64, 600, false);
    measure(64, 32, 2_500, true);
}
