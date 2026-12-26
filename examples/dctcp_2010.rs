//! the queue of DCTCP against its analysis (Alizadeh et al., SIGCOMM 2010, Section 3.3):
//!   cargo run --release --example dctcp_2010
//! `flows` long flows share one link of 10 Gb/s with a round trip of 100 us. the
//! switch marks a packet that finds more than 40 queued, and the gain is 1/16.
//! the table is printed for five senders: the paper's, ns-3's with its window reduction at once
//! and as it ships, Linux's, and the paper's with its window held for a round trip after
//! a reduction. each is a preset, with the scenario's RTO and every packet acknowledged. with
//! two arguments it times a run instead, for the comparison with ns-3:
//!   cargo run --release --example dctcp_2010 -- 40 1
//! is 40 flows for 1 s

use margay::kernel::{Duration, Sequential, Time};
use margay::model::presets::{dctcp_2010, linux_6_18, ns_3_49};
use margay::model::tcp::{self, Algorithm, Cause, Config, Dctcp, Reduction, Tcp};
use margay::model::{
    Arrivals, Built, Flow, Link, Loss, MarkAt, Marking, Network, Queue, Record, Speed,
};
use std::error::Error;
use std::time::Instant;

/// a packet: 1,460 bytes of payload and 40 of headers
const PACKET: u64 = 1_500;
/// 10 Gb/s
const BYTE: Duration = Duration::from_ps(800);
const MARK_ABOVE: u64 = 40;
/// four cables and two packets and two acknowledgements on the wire: 100 us
const CABLE: Duration = Duration::from_ps((100_000_000 - 2 * 800 * 1_500 - 2 * 800 * 40) / 4);
const LINK: Link = Link {
    speed: Speed::per_byte(BYTE),
    preamble: 0,
    ifg: 0,
    delay: CABLE,
    loss: Loss::None,
};
const ROOMY: [Queue; 1] = [Queue {
    size: u64::MAX,
    marking: None,
    trim: None,
}];

/// what the queue toward the receiver did between two times, in packets
struct Seen {
    most: u64,
    /// above 1% of the samples, and above 99%
    low: u64,
    high: u64,
    mean: f64,
    /// time between two reductions of one flow, on average
    period: Duration,
    dropped: u64,
}

/// the sender of a preset in this scenario: its RTO, and every packet acknowledged
const fn sender(preset: Config) -> Config {
    Config {
        min_rto: dctcp_2010::MIN_RTO,
        delayed_ack: None,
        ..preset
    }
}

/// a sender: its timers and its DCTCP, and how its window grows
type Sender = (Config, Algorithm);

fn network(flows: u32, (config, growth): Sender) -> Result<Built<Tcp>, Box<dyn Error>> {
    let marking = [Queue {
        size: 1_000 * PACKET,
        marking: Some(Marking {
            kmin: MARK_ABOVE * PACKET,
            kmax: MARK_ABOVE * PACKET,
            pmax: Marking::ALWAYS,
            at: MarkAt::Enqueue,
            last_hop: true,
        }),
        trim: None,
    }];
    let mut network = Network::new(1);
    let switch = network.switch(Duration::ZERO);
    let receiver = network.host(
        switch,
        LINK,
        (&marking, &ROOMY),
        Tcp::new(config, growth),
        Arrivals,
    )?;
    for id in 0..flows {
        let sender = network.host(
            switch,
            LINK,
            (&ROOMY, &ROOMY),
            Tcp::new(config, growth),
            Arrivals,
        )?;
        let flow = Flow {
            dst: receiver,
            id,
            size: 1 << 50,
        };
        // not all in the same picosecond
        let start = Time::ZERO + Duration::from_us(u64::from(id) * 7);
        network.start(start, sender, flow)?;
    }
    Ok(network.build()?)
}

fn run(flows: u32, sender: Sender, from: Duration, to: Duration) -> Result<Seen, Box<dyn Error>> {
    let built = network(flows, sender)?;
    let mut run = Sequential::new(built.inputs);
    let mut trace = Vec::new();
    run.run(Time::ZERO + from, &mut ())?;
    let (mut samples, mut now) = (Vec::new(), Time::ZERO + from);
    // the queue once for every packet the link can carry
    while now < Time::ZERO + to {
        now = now + BYTE * PACKET;
        run.run(now, &mut trace)?;
        let port = &run
            .node(built.switches[0])
            .switch()
            .ok_or("a switch")?
            .ports()[0];
        samples.push(port.queue_length() / PACKET);
    }
    samples.sort_unstable();
    let cut = |(_, _, record): &(Time, _, _)| {
        let cause = Cause::Ecn;
        matches!(record, Record::Transport(tcp::Record::CwndReduced { cause: c, .. }) if *c == cause)
    };
    let cuts = trace.iter().filter(|record| cut(record)).count() as u64;
    let counters = run
        .node(built.switches[0])
        .switch()
        .ok_or("a switch")?
        .ports()[0]
        .counters();
    Ok(Seen {
        most: samples[samples.len() - 1],
        low: samples[samples.len() / 100],
        high: samples[samples.len() * 99 / 100],
        mean: samples.iter().sum::<u64>() as f64 / samples.len() as f64,
        period: Duration::from_ps((to - from).as_ps() * u64::from(flows) / cuts.max(1)),
        dropped: counters.dropped,
    })
}

/// wall time of `seconds` of `flows` flows, nothing recorded
#[expect(
    clippy::disallowed_methods,
    reason = "the clock is read outside the run"
)]
fn time(flows: u32, seconds: u64) -> Result<(), Box<dyn Error>> {
    let paper = Config::new(dctcp_2010::MIN_RTO, Some(dctcp_2010::DCTCP));
    let built = network(flows, (paper, Algorithm::RENO))?;
    let mut run = Sequential::new(built.inputs);
    let start = Instant::now();
    run.run(Time::ZERO + Duration::from_ms(1_000 * seconds), &mut ())?;
    let wall = start.elapsed();
    let counters = run
        .node(built.switches[0])
        .switch()
        .ok_or("a switch")?
        .ports()[0]
        .counters();
    println!(
        "flows {flows} simulated_s {seconds} wall_s {:.3} events {} packets {} dropped {}",
        wall.as_secs_f64(),
        run.delivered(),
        counters.packets,
        counters.dropped,
    );
    Ok(())
}

fn main() -> Result<(), Box<dyn Error>> {
    let args: Vec<String> = std::env::args().collect();
    match &args[1..] {
        [] => {}
        [flows, seconds] => return time(flows.parse()?, seconds.parse()?),
        _ => return Err("usage: dctcp_2010 [flows seconds]".into()),
    }
    println!("flows  most queued (analysis)  swing (analysis)  period in round trips (analysis)");
    let held = |dctcp| Dctcp {
        reduction: Reduction::Cwr,
        ..dctcp
    };
    let paper = Config::new(dctcp_2010::MIN_RTO, None);
    let with = |dctcp, tcp| Config {
        dctcp: Some(dctcp),
        ..tcp
    };
    let senders = [
        (
            with(dctcp_2010::DCTCP, paper),
            Algorithm::RENO,
            "dctcp-2010:",
        ),
        (
            with(held(ns_3_49::DCTCP), ns_3_49::TCP),
            ns_3_49::RENO,
            "ns-3.49, the window cut at once:",
        ),
        (ns_3_49::TCP_DCTCP, ns_3_49::RENO, "ns-3.49:"),
        (linux_6_18::TCP_DCTCP, linux_6_18::RENO, "linux-6.18:"),
        (
            with(held(dctcp_2010::DCTCP), paper),
            Algorithm::RENO,
            "dctcp-2010, the window held for a round trip after a cut:",
        ),
    ];
    for (config, growth, name) in senders {
        let config = (sender(config), growth);
        println!("{name}");
        for flows in [2u32, 10, 40] {
            let seen = run(flows, config, Duration::from_ms(50), Duration::from_ms(150))?;
            assert_eq!(seen.dropped, 0, "marks keep the queue far below its limit");
            // packets a round trip of 100 us carries, plus the threshold
            let pipe = 100e-6 * 10e9 / (8.0 * PACKET as f64) + MARK_ABOVE as f64;
            let swing = 0.5 * (2.0 * f64::from(flows) * pipe).sqrt();
            let period = 0.5 * (2.0 * pipe / f64::from(flows)).sqrt();
            // a round trip takes the queue's time too
            let trip = 100.0 + seen.mean * (BYTE * PACKET).as_ps() as f64 / 1e6;
            println!(
                "{flows:>5} {:>12} ({:>3}) {:>11} ({swing:>4.1}) {:>18.2} ({period:.2})",
                seen.most,
                MARK_ABOVE + u64::from(flows),
                seen.high - seen.low,
                seen.period.as_ps() as f64 / 1e6 / trip,
            );
        }
    }
    Ok(())
}
