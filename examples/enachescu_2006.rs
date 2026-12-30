//! a router with a buffer of ten packets (Enachescu et al., INFOCOM 2006):
//!   cargo run --release --features mimalloc --example enachescu_2006 [-- figure]
//! long TCP flows with at most 32 packets of 1,000 bytes in flight share a link, with RTTs
//! evenly from 80 to 120 ms. prints the throughput of the link over its capacity, as Figures 1,
//! 3, 4 and 5(b) of the paper do, for Reno and for Reno that paces its window over an RTT.
//! with arguments it prints one run:
//!   cargo run --release --features mimalloc --example enachescu_2006 -- reno 40 100 10 1000 32 100 300 1
//! is Reno or `paced`, 40 flows, a link of 100 Mb/s, a buffer of 10 packets, access links of
//! 1,000 Mb/s, a window of 32 packets, counted from 100 s to 300 s, and seed 1

use margay::kernel::{Duration, Parallel, Time};
use margay::model::presets::enachescu_2006::{PACKET_SIZE, TCP, TCP_PACED};
use margay::model::tcp::{Algorithm, Config, Tcp};
use margay::model::{Flow, Link, Network, Queue, Random, Speed};
use std::error::Error;

type Fail = Box<dyn Error>;

/// the cables of the link and of the receivers
const SHORT: Duration = Duration::from_ms(1);
/// flows start over this long
const STARTS: u64 = 10;
const ROOMY: [Queue; 1] = [Queue::new(u64::MAX)];

#[derive(Clone, Copy)]
struct Scenario {
    config: Config,
    flows: u32,
    /// kb/s, of the link and of each host's own
    link: u64,
    access: u64,
    /// packets
    buffer: u64,
    /// seconds
    from: u64,
    to: u64,
    seed: u64,
}

impl Scenario {
    /// the share of the link in use from `from` to `to`
    fn run(self) -> Result<f64, Fail> {
        let link = |kbps: u64, delay| {
            Link::new(
                Speed::per_byte(Duration::from_ps(8_000_000_000 / kbps)),
                delay,
            )
        };
        // `buffer` packets wait, and one more is on the wire
        let queue = [Queue::new((self.buffer + 1) * PACKET_SIZE)];
        let mut network = Network::new(self.seed);
        let [near, far] = [(); 2].map(|()| network.switch(Duration::ZERO));
        network.link(near, far, link(self.link, SHORT), &queue)?;
        let mut random = Random::new(self.seed, u32::MAX, 0);
        for id in 0..self.flows {
            let step = 40_000 * (2 * u64::from(id) + 1) / (2 * u64::from(self.flows));
            let rtt = Duration::from_ms(80) + Duration::from_us(step);
            let cable = Duration::from_ps(rtt.as_ps() / 2) - SHORT * 2;
            let mut host = |switch, link| {
                let tcp = Tcp::new(self.config, Algorithm::RENO);
                network.host(switch, link, (&ROOMY, &ROOMY), tcp, ())
            };
            let sender = host(near, link(self.access, cable))?;
            // the receiver's link is never the limit
            let dst = host(far, link(self.link.max(self.access), SHORT))?;
            let size = 1 << 50;
            let start = Duration::from_us(random.below(STARTS * 1_000_000));
            network.start(Time::ZERO + start, sender, Flow::new(dst, id, size))?;
        }
        let (inputs, nodes) = network.build()?;
        let mut run = Parallel::new(inputs, 1);
        let mut carried = |until: u64| -> Result<u64, Fail> {
            run.run(Time::ZERO + Duration::from_s(until), &mut ())?;
            Ok(run.node(nodes.switches[0]).port(0).counters().bytes)
        };
        let (before, after) = (carried(self.from)?, carried(self.to)?);
        let most = self.link * 1_000 / 8 * (self.to - self.from);
        Ok((after - before) as f64 / most as f64)
    }
}

fn main() -> Result<(), Fail> {
    let arguments: Vec<String> = std::env::args().skip(1).collect();
    let base = Scenario {
        config: TCP,
        flows: 40,
        link: 100_000,
        access: 1_000_000,
        buffer: 10,
        from: 100,
        to: 300,
        seed: 1,
    };
    if let [scheme, numbers @ ..] = &arguments[..]
        && numbers.len() == 8
    {
        let numbers: Vec<u64> = numbers
            .iter()
            .map(|n| n.parse())
            .collect::<Result<_, _>>()?;
        let config = match scheme.as_str() {
            "reno" => TCP,
            "paced" => TCP_PACED,
            other => return Err(format!("{other}: reno or paced").into()),
        };
        let one = Scenario {
            config: Config {
                receive_window: Some(numbers[4] as u32),
                ..config
            },
            flows: numbers[0] as u32,
            link: numbers[1] * 1_000,
            buffer: numbers[2],
            access: numbers[3] * 1_000,
            from: numbers[5],
            to: numbers[6],
            seed: numbers[7],
        };
        println!("{:.3}", one.run()?);
        return Ok(());
    }
    let figure = match &arguments[..] {
        [] => None,
        [figure] if ["1", "3", "4", "5b"].contains(&figure.as_str()) => Some(figure.as_str()),
        _ => return Err("one of the figures 1, 3, 4 and 5b, a whole run, or none".into()),
    };
    let wanted = |name: &str| figure.is_none_or(|figure| figure == name);
    if wanted("1") {
        println!("Figure 1: utilization, 40 flows, 100 Mb/s\nbuffer, packets  NewReno  paced");
        for buffer in [1, 2, 5, 10, 20, 50, 100, 200, 500, 1_000] {
            let [reno, paced] = [TCP, TCP_PACED].map(|config| {
                Scenario {
                    config,
                    buffer,
                    ..base
                }
                .run()
            });
            println!("{buffer:>15} {:>8.3} {:>6.3}", reno?, paced?);
        }
    }
    if wanted("3") {
        println!(
            "Figure 3: throughput at 80% load, buffer of 10 packets\nflows  NewReno  paced  NewReno, 5 Mb/s access links"
        );
        for flows in [10, 40, 100, 200, 400] {
            // 32 packets an RTT of 100 ms from each flow are 80% of the link
            let link = u64::from(flows) * 3_200;
            let to = 200;
            let scenario = Scenario {
                flows,
                link,
                to,
                ..base
            };
            let [reno, paced] =
                [TCP, TCP_PACED].map(|config| Scenario { config, ..scenario }.run());
            let slow = Scenario {
                access: 5_000,
                ..scenario
            }
            .run()?;
            println!("{flows:>5} {:>8.3} {:>6.3} {slow:>28.3}", reno?, paced?);
        }
    }
    if wanted("4") {
        println!(
            "Figure 4: utilization, paced, 100 Mb/s\nbuffer, packets    20     40    100    200 flows"
        );
        for buffer in [1, 2, 5, 10, 20, 50, 100, 1_000] {
            print!("{buffer:>15}");
            for flows in [20, 40, 100, 200] {
                let scenario = Scenario {
                    config: TCP_PACED,
                    buffer,
                    flows,
                    ..base
                };
                print!(" {:>6.3}", scenario.run()?);
            }
            println!();
        }
    }
    if wanted("5b") {
        println!(
            "Figure 5(b): utilization, NewReno, windows of up to 10,000, 1 Gb/s, buffer of 10 packets\naccess Mb/s   100    200 flows"
        );
        for mbps in [1, 2, 4, 6, 8, 10, 12, 14, 16, 18] {
            print!("{mbps:>11}");
            for flows in [100, 200] {
                let config = Config {
                    receive_window: Some(10_000),
                    ..TCP
                };
                let scenario = Scenario {
                    config,
                    flows,
                    link: 1_000_000,
                    access: mbps * 1_000,
                    to: 200,
                    ..base
                };
                print!(" {:>6.3}", scenario.run()?);
            }
            println!();
        }
    }
    Ok(())
}
