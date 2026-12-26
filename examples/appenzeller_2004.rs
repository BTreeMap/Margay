//! the buffer a router needs for many long TCP flows (Appenzeller, Keslassy and McKeown,
//! SIGCOMM 2004, Section 5.2):
//!   cargo run --release --example appenzeller_2004
//! n long flows share a link of 155 Mb/s behind a buffer of 0.5 to 3 times RTT x C / sqrt(n)
//! packets, where RTT x C is 1,291 packets. the paper gives how much of the link they use,
//! from its model, from ns-2 and from a router. this prints margay's beside them.
//! with arguments it prints one run and changes what the paper does not give:
//!   cargo run --release --example appenzeller_2004 -- 100 64 80 120 1
//! is 100 flows, a buffer of 64 packets, round trips from 80 to 120 ms and seed 1

use margay::kernel::{Duration, Sequential, Time};
use margay::model::presets::appenzeller_2004::{BYTE, MIN_RTO, PACKET, TABLE};
use margay::model::tcp::{Algorithm, Config, Tcp};
use margay::model::{Arrivals, Built, Flow, Link, Loss, Network, Queue, Random, Speed};
use std::error::Error;

/// 1 Gb/s: the links to hosts are not the limit
const FAST: Duration = Duration::from_ps(8_000);
/// the cable of the link the flows share, and of the receiver's
const SHORT: Duration = Duration::from_ms(1);
/// flows start over this long, and what happens before `FROM` is not counted
const STARTS: Duration = Duration::from_s(20);
const FROM: Duration = Duration::from_s(100);
const TO: Duration = Duration::from_s(400);
const ROOMY: [Queue; 1] = [Queue {
    size: u64::MAX,
    marking: None,
    trim: None,
}];

/// the share of the link used from `FROM` to `TO`, and the packets its buffer dropped
fn run(
    flows: u32,
    buffer: u64,
    trips: (u64, u64),
    seed: u64,
) -> Result<(f64, u64), Box<dyn Error>> {
    let link = |byte, delay| Link {
        speed: Speed::per_byte(byte),
        preamble: 0,
        ifg: 0,
        delay,
        loss: Loss::None,
    };
    // `buffer` packets wait, and one more is on the wire
    let queue = [Queue {
        size: (buffer + 1) * PACKET,
        marking: None,
        trim: None,
    }];
    let config = Config::new(MIN_RTO, None);
    let mut network = Network::new(seed);
    let (near, far) = (
        network.switch(Duration::ZERO),
        network.switch(Duration::ZERO),
    );
    network.link(near, far, link(BYTE, SHORT), &queue)?;
    let receiver = network.host(
        far,
        link(FAST, SHORT),
        (&ROOMY, &ROOMY),
        Tcp::new(config, Algorithm::RENO),
        Arrivals,
    )?;
    let mut random = Random::new(seed, u32::MAX, 0);
    for id in 0..flows {
        // a round trip of its own: twice the three cables
        let trip = Duration::from_ms(trips.0)
            + Duration::from_us(random.below((trips.1 - trips.0) * 1_000 + 1));
        let cable = Duration::from_ps(trip.as_ps() / 2) - SHORT - SHORT;
        let sender = network.host(
            near,
            link(FAST, cable),
            (&ROOMY, &ROOMY),
            Tcp::new(config, Algorithm::RENO),
            Arrivals,
        )?;
        let flow = Flow {
            dst: receiver,
            id,
            size: 1 << 50,
        };
        let start = Duration::from_us(random.below(STARTS.as_ps() / 1_000_000));
        network.start(Time::ZERO + start, sender, flow)?;
    }
    let Built {
        inputs, switches, ..
    } = network.build()?;
    let mut run = Sequential::new(inputs);
    let mut counters = |until: Duration| -> Result<_, Box<dyn Error>> {
        run.run(Time::ZERO + until, &mut ())?;
        let switch = run.node(switches[0]).switch().ok_or("a switch")?;
        Ok(switch.ports()[0].counters())
    };
    let (before, after) = (counters(FROM)?, counters(TO)?);
    let carried = (after.bytes - before.bytes) as f64 * BYTE.as_ps() as f64;
    Ok((
        carried / (TO - FROM).as_ps() as f64,
        after.dropped - before.dropped,
    ))
}

fn main() -> Result<(), Box<dyn Error>> {
    let arguments: Vec<u64> = (std::env::args().skip(1))
        .map(|argument| argument.parse())
        .collect::<Result<_, _>>()?;
    if let [flows, buffer, least, most, seed] = arguments[..] {
        let (used, dropped) = run(flows as u32, buffer, (least, most), seed)?;
        println!("used {:.2}%, {dropped} dropped", used * 100.0);
        return Ok(());
    }
    println!("flows  buffer  packets | model   ns-2  router | margay");
    for row in TABLE {
        let (used, _) = run(row.flows, row.packets, (80, 120), 1)?;
        println!(
            "{:>5} {:>6.1}x {:>8} | {:>5.1} {:>6.1} {:>7.1} | {:>6.1}",
            row.flows,
            row.times,
            row.packets,
            row.model,
            row.ns2,
            row.router,
            used * 100.0
        );
    }
    Ok(())
}
