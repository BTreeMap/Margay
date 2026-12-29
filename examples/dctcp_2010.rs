//! the queue of DCTCP against its analysis (Alizadeh et al., SIGCOMM 2010, Section 3.3):
//!   cargo run --release --features mimalloc --example dctcp_2010
//! `flows` long flows share one link of 10 Gb/s with a round trip of 100 us. the
//! switch marks a packet that finds more than 40 queued, and the gain is 1/16.
//! the table is printed for five senders: the paper's, ns-3's with its window reduction at once
//! and as it ships, Linux's, and the paper's with its window held for a round trip after
//! a reduction. each is a preset, with the scenario's RTO and every packet acknowledged.
//!   cargo run --release --features mimalloc --example dctcp_2010 -- classic
//! has Reno and CUBIC in place of DCTCP, which answer a mark as a loss (RFC 3168). with two
//! arguments it times a run instead, for the comparison with ns-3:
//!   cargo run --release --features mimalloc --example dctcp_2010 -- 40 1
//! is 40 flows for 1 s

use margay::kernel::{Duration, Parallel, Time};
use margay::model::presets::{dctcp_2010, linux_6_18, ns_3_49, pfabric_2013, rfc_9438};
use margay::model::tcp::{self, Algorithm, Cause, Config, Dctcp, EcnMode, Reduction, Tcp};
use margay::model::{Flow, Link, MarkAt, Marking, Network, Queue, Record, Speed};
use std::error::Error;
use std::time::Instant;

/// a packet: 1,460 bytes of payload and 40 of headers
const PACKET: u64 = 1_500;
/// 10 Gb/s
const BYTE: Duration = Duration::from_ps(800);
const MARK_ABOVE: u64 = 40;
/// four cables and two packets and two acknowledgements on the wire: 100 us
const CABLE: Duration = Duration::from_ps((100_000_000 - 2 * 800 * 1_500 - 2 * 800 * 40) / 4);
const LINK: Link = Link::new(Speed::per_byte(BYTE), CABLE);
const ROOMY: [Queue; 1] = [Queue::new(u64::MAX)];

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

impl Seen {
    /// the period in round trips, which take the queue's time too
    fn trips(&self) -> f64 {
        let trip = 100.0 + self.mean * (BYTE * PACKET).as_ps() as f64 / 1e6;
        self.period.as_ps() as f64 / 1e6 / trip
    }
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

fn network(flows: u32, (config, growth): Sender) -> Result<Network<Tcp>, Box<dyn Error>> {
    let marking = [Queue {
        marking: Some(Marking {
            kmin: MARK_ABOVE * PACKET,
            kmax: MARK_ABOVE * PACKET,
            pmax: Marking::ALWAYS,
            at: MarkAt::Enqueue,
            last_hop: true,
        }),
        ..Queue::new(1_000 * PACKET)
    }];
    let mut network = Network::new(1);
    let switch = network.switch(Duration::ZERO);
    let receiver = network.host(
        switch,
        LINK,
        (&marking, &ROOMY),
        Tcp::new(config, growth),
        (),
    )?;
    for id in 0..flows {
        let sender = network.host(switch, LINK, (&ROOMY, &ROOMY), Tcp::new(config, growth), ())?;
        let flow = Flow {
            dst: receiver,
            id,
            size: 1 << 50,
        };
        // not all in the same picosecond
        let start = Time::ZERO + Duration::from_us(u64::from(id) * 7);
        network.start(start, sender, flow)?;
    }
    Ok(network)
}

fn run(flows: u32, sender: Sender, from: Duration, to: Duration) -> Result<Seen, Box<dyn Error>> {
    let (inputs, nodes) = network(flows, sender)?.build()?;
    let mut run = Parallel::new(inputs, 1);
    let mut trace = Vec::new();
    run.run(Time::ZERO + from, &mut ())?;
    let (mut samples, mut now) = (Vec::new(), Time::ZERO + from);
    // the queue once for every packet the link can carry
    while now < Time::ZERO + to {
        now = now + BYTE * PACKET;
        run.run(now, &mut trace)?;
        let port = run.node(nodes.switches[0]).port(0);
        samples.push(port.queue_length() / PACKET);
    }
    samples.sort_unstable();
    let cut = |(_, _, record): &(Time, _, _)| {
        let cause = Cause::Ecn;
        matches!(record, Record::Transport(tcp::Record::CwndReduced { cause: c, .. }) if *c == cause)
    };
    let cuts = trace.iter().filter(|record| cut(record)).count() as u64;
    let counters = run.node(nodes.switches[0]).port(0).counters();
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
    let paper = Config {
        ecn: EcnMode::Dctcp(dctcp_2010::DCTCP),
        ..Config::new(dctcp_2010::MIN_RTO)
    };
    let (inputs, nodes) = network(flows, (paper, Algorithm::RENO))?.build()?;
    let mut run = Parallel::new(inputs, 1);
    let start = Instant::now();
    run.run(Time::ZERO + Duration::from_ms(1_000 * seconds), &mut ())?;
    let wall = start.elapsed();
    let counters = run.node(nodes.switches[0]).port(0).counters();
    println!(
        "flows {flows} simulated_s {seconds} wall_s {:.3} events {} packets {} dropped {}",
        wall.as_secs_f64(),
        run.events(),
        counters.packets,
        counters.dropped,
    );
    Ok(())
}

/// Reno and CUBIC with the ECN of RFC 3168, as ns-3 has them
fn classic() -> Result<(), Box<dyn Error>> {
    println!("flows  max queue  amplitude   mean  period in RTTs");
    use Reduction::{Cwr, Prr};
    for (growth, reduction, name) in [
        (ns_3_49::RENO, Cwr, "Reno, immediate reduction:"),
        (ns_3_49::RENO, Prr, "Reno, PRR:"),
        (
            linux_6_18::CUBIC,
            Cwr,
            "CUBIC of Linux, immediate reduction:",
        ),
        (linux_6_18::CUBIC, Prr, "CUBIC of Linux, PRR:"),
        (
            rfc_9438::CUBIC,
            Cwr,
            "CUBIC of RFC 9438, immediate reduction:",
        ),
        (rfc_9438::CUBIC, Prr, "CUBIC of RFC 9438, PRR:"),
    ] {
        println!("{name}");
        let config = sender(Config {
            ecn: EcnMode::Classic(reduction),
            ..ns_3_49::TCP
        });
        for flows in [2u32, 10, 40] {
            let between = (Duration::from_ms(50), Duration::from_ms(150));
            let seen = run(flows, (config, growth), between.0, between.1)?;
            println!(
                "{flows:>5} {:>10} {:>10} {:>6.1} {:>15.2}",
                seen.most,
                seen.high - seen.low,
                seen.mean,
                seen.trips(),
            );
        }
    }
    Ok(())
}

fn main() -> Result<(), Box<dyn Error>> {
    let args: Vec<String> = std::env::args().collect();
    match &args[1..] {
        [] => {}
        [classic] if classic == "classic" => return self::classic(),
        [flows, seconds] => return time(flows.parse()?, seconds.parse()?),
        _ => return Err("usage: dctcp_2010 [classic | flows seconds]".into()),
    }
    println!("flows  max queue (analysis)  amplitude (analysis)  period in RTTs (analysis)");
    let held = |dctcp| Dctcp {
        reduction: Reduction::Cwr,
        ..dctcp
    };
    let paper = Config::new(dctcp_2010::MIN_RTO);
    let with = |dctcp, tcp| Config {
        ecn: EcnMode::Dctcp(dctcp),
        ..tcp
    };
    let senders = [
        (
            with(dctcp_2010::DCTCP, paper),
            Algorithm::RENO,
            "dctcp-2010:",
        ),
        (
            with(dctcp_2010::DCTCP, paper),
            pfabric_2013::RENO,
            "dctcp-2010, growth as in the authors' ns-2:",
        ),
        (
            with(held(ns_3_49::DCTCP), ns_3_49::TCP),
            ns_3_49::RENO,
            "ns-3.49, immediate reduction:",
        ),
        (ns_3_49::TCP_DCTCP, ns_3_49::RENO, "ns-3.49:"),
        (linux_6_18::TCP_DCTCP, linux_6_18::RENO, "linux-6.18:"),
        (
            with(held(dctcp_2010::DCTCP), paper),
            Algorithm::RENO,
            "dctcp-2010, no growth for an RTT after a reduction:",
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
            println!(
                "{flows:>5} {:>10} ({:>3})      {:>10} ({swing:>4.1})     {:>10.2} ({period:.2})",
                seen.most,
                MARK_ABOVE + u64::from(flows),
                seen.high - seen.low,
                seen.trips(),
            );
        }
    }
    Ok(())
}
