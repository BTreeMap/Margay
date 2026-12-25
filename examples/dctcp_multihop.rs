//! DCTCP over two bottlenecks (Alizadeh et al., SIGCOMM 2010, Section 4.1, Figure 17):
//!   cargo run --release --example dctcp_multihop
//! two switches joined by 10 Gb/s, every host on 1 Gb/s. 10 senders at the first switch
//! (S1) and 10 at the second (S3) send to one receiver at the second (R1). 20 more at
//! the first (S2) each send to a receiver of their own at the second (R2). the line
//! between the switches and the line to R1 are both asked for more than they carry, and
//! the flows of S1 cross both. the paper measured 46 Mb/s for a sender of S1, 54 for
//! one of S3 and about 475 for one of S2, on a testbed.
//! with two arguments receivers answer every second segment, as the testbed's did:
//!   cargo run --release --example dctcp_multihop -- 1 10
//! is a wait of 1 ms for a lone segment, and a patience of 10 ms at least

use margay::kernel::{Duration, NodeId, Sequential, Time};
use margay::model::tcp::{Config, Flow, Shrink, Tcp};
use margay::model::{Address, Class, Device, Line, Mark, Network};
use std::error::Error;

const PACKET: u64 = 1_500;
/// the paper's switches have 4 MB
const BUFFER: u64 = 4_000_000;
/// 10 us, as in the example of ns-3 for this figure. the paper does not give its cables
const CABLE: Duration = Duration::from_us(10);
const HOST: Line = Line {
    byte: Duration::from_ps(8_000),
    preamble: 0,
    gap: 0,
    reach: CABLE,
};
const TRUNK: Line = Line {
    byte: Duration::from_ps(800),
    ..HOST
};
const ROOMY: [Class; 1] = [Class {
    limit: u64::MAX,
    mark: None,
    trim: None,
}];

/// a queue that marks a packet that finds more than `packets` queued
fn marking(packets: u64) -> [Class; 1] {
    [Class {
        limit: BUFFER,
        mark: Some(Mark {
            none: packets * PACKET,
            all: packets * PACKET,
            on_arrival: true,
        }),
        trim: None,
    }]
}

type Rates = Result<[Vec<f64>; 3], Box<dyn Error>>;

/// megabits a second on the wire from each sender of S1, S2 and S3, over the fifth second
fn run((shrink, least): (Shrink, u32), (delayed, patience): (Option<Duration>, Duration)) -> Rates {
    let config = Config {
        shrink,
        least,
        delayed,
        ..Config::new(patience, Some(4))
    };
    // the paper's thresholds: 20 packets at 1 Gb/s, 65 at 10 Gb/s
    let (slow, fast) = (marking(20), marking(65));
    let mut network = Network::new(1);
    let first = network.switch(Duration::ZERO);
    let second = network.switch(Duration::ZERO);
    network.trunk(first, second, TRUNK, &fast)?;
    let mut hosts = |switch, count: u32| -> Result<Vec<Address>, Box<dyn Error>> {
        let host = |_| network.host(switch, HOST, (&slow, &ROOMY), Tcp::new(config));
        Ok((0..count).map(host).collect::<Result<_, _>>()?)
    };
    let (s1, s2) = (hosts(first, 10)?, hosts(first, 20)?);
    let (s3, r1, r2) = (hosts(second, 10)?, hosts(second, 1)?, hosts(second, 20)?);
    // 40 flows start over the first second
    let mut starts = (0..).map(|flow| Time::ZERO + Duration::from_ms(25 * flow));
    let mut start = |from: &Address, to: &Address| {
        let flow = Flow {
            to: *to,
            id: 0,
            bytes: 1 << 50,
            entropy: 0,
        };
        network.start(starts.next().unwrap_or(Time::ZERO), *from, flow)
    };
    for (near, far) in s1.iter().zip(&s3) {
        start(near, &r1[0])?;
        start(far, &r1[0])?;
    }
    for (from, to) in s2.iter().zip(&r2) {
        start(from, to)?;
    }
    let built = network.build()?;
    // hosts are numbered as they were made
    let groups: [&[NodeId]; 3] = [
        &built.hosts[..10],
        &built.hosts[10..30],
        &built.hosts[30..40],
    ];
    let mut run = Sequential::new(built.inputs);
    let sent = |run: &Sequential<Device<Tcp>>, host: &NodeId| {
        let host = run.node(*host).host().ok_or("a host")?;
        Ok::<u64, Box<dyn Error>>(host.port().counts().bytes)
    };
    run.run(Time::ZERO + Duration::from_s(4), &mut ())?;
    let mut before = Vec::new();
    for group in groups {
        before.push(
            group
                .iter()
                .map(|host| sent(&run, host))
                .collect::<Result<Vec<_>, _>>()?,
        );
    }
    run.run(Time::ZERO + Duration::from_s(5), &mut ())?;
    let mut rates: [Vec<f64>; 3] = Default::default();
    for ((group, before), rates) in groups.iter().zip(before).zip(&mut rates) {
        for (host, before) in group.iter().zip(before) {
            rates.push((sent(&run, host)? - before) as f64 * 8.0 / 1e6);
        }
    }
    Ok(rates)
}

fn main() -> Result<(), Box<dyn Error>> {
    let args: Vec<String> = std::env::args().collect();
    let timers = match &args[1..] {
        [] => (None, Duration::from_ms(10)),
        [wait, patience] => (
            Some(Duration::from_ms(wait.parse()?)),
            Duration::from_ms(patience.parse()?),
        ),
        _ => return Err("usage: dctcp_multihop [wait_ms patience_ms]".into()),
    };
    let senders = [
        ((Shrink::AtOnce, 1), "the paper's sender"),
        ((Shrink::AtOnce, 2), "the paper's sender, two segments kept"),
        ((Shrink::Spread, 2), "Linux's sender"),
    ];
    println!(
        "Mb/s of a sender: mean (least to most)     S1 (paper 46)     S3 (paper 54)    S2 (paper 475)"
    );
    for (sender, name) in senders {
        let [s1, s2, s3] = run(sender, timers)?;
        let show = |rates: &[f64]| {
            let mean = rates.iter().sum::<f64>() / rates.len() as f64;
            let least = rates.iter().copied().fold(f64::INFINITY, f64::min);
            let most = rates.iter().copied().fold(0.0, f64::max);
            format!("{mean:>5.1} ({least:.1} to {most:.1})")
        };
        println!(
            "{name:<40} {:>17} {:>17} {:>17}",
            show(&s1),
            show(&s3),
            show(&s2)
        );
    }
    Ok(())
}
