//! five Vegas flows with different RTTs share a link, and each keeps two packets queued (Low,
//! Peterson and Wang, Understanding TCP Vegas, 2000, Section 6.1.1):
//!   cargo run --release --example low_2000 [-- seconds]
//! prints for each flow its lowest RTT and its mean RTT in ms, its rate in KB/s and its mean
//! window in packets, and the mean queue in packets, from 20 s on

use margay::kernel::{Duration, Parallel, Time};
use margay::model::presets::low_2000::{BOTTLENECK, DELAYS, HOST, TCP, VEGAS};
use margay::model::tcp::{Algorithm, Tcp};
use margay::model::{Arrivals, Flow, HostId, Link, Loss, Network, Queue, Speed};
use std::error::Error;

const PACKET: u64 = (TCP.mss + TCP.header) as u64;
/// from router to router
const BETWEEN: Duration = Duration::from_ms(5);
/// seconds
const WARM_UP: u64 = 20;
/// in a second
const SAMPLES: u64 = 1_000;

fn main() -> Result<(), Box<dyn Error>> {
    let seconds: u64 = std::env::args()
        .nth(1)
        .map_or(Ok(60), |text| text.parse())?;
    let link = |speed: Speed, delay| Link {
        speed,
        preamble: 0,
        ifg: 0,
        delay,
        loss: Loss::None,
    };
    let queue = [Queue::new(1 << 40)];
    let mut network = Network::new(1);
    let routers = [(); 2].map(|()| network.switch(Duration::ZERO));
    network.link(routers[0], routers[1], link(BOTTLENECK, BETWEEN), &queue)?;
    for router in routers {
        for delay in DELAYS {
            let own = (delay - BETWEEN * 2).as_ps() / 4;
            let link = link(HOST, Duration::from_ps(own));
            let tcp = Tcp::new(TCP, VEGAS);
            network.host(router, link, (&queue, &queue), tcp, Arrivals)?;
        }
    }
    let flows = DELAYS.len() as u32;
    for host in 0..flows {
        let flow = Flow {
            dst: HostId(flows + host),
            id: 0,
            size: 1 << 40,
        };
        network.start(Time::ZERO, HostId(host), flow)?;
    }
    let built = network.build()?;
    let mut run = Parallel::new(built.inputs, 1);
    let (from, until) = (WARM_UP * SAMPLES, seconds.max(WARM_UP + 1) * SAMPLES);
    let (mut queued, mut windows) = (0, [0; DELAYS.len()]);
    let mut began = [0; DELAYS.len()];
    let mut done = began;
    for sample in from..=until {
        run.run(Time::ZERO + Duration::from_ms(sample), &mut ())?;
        for (flow, host) in built.hosts[..DELAYS.len()].iter().enumerate() {
            let tcp = run.node(*host).host().ok_or("a host")?.transport();
            done[flow] = tcp.snd_una(0).ok_or("a flow")?;
            windows[flow] += tcp.cwnd(0).ok_or("a flow")?;
        }
        if sample == from {
            began = done;
        }
        // the first port of the first router, without the packet on the wire
        let port = &run
            .node(built.switches[0][0])
            .ports()
            .next()
            .ok_or("a port")?;
        queued += port.queue_length();
    }
    let samples = (until - from + 1) as f64;
    for (flow, host) in built.hosts[..DELAYS.len()].iter().enumerate() {
        let tcp = run.node(*host).host().ok_or("a host")?.transport();
        let Some(Algorithm::Vegas(vegas)) = tcp.congestion(0) else {
            return Err("not Vegas".into());
        };
        let base = vegas.base_rtt().ok_or("an RTT")?.as_ps() as f64 / 1e9;
        // headers count, as in the paper
        let sent = (done[flow] - began[flow]) as f64 * PACKET as f64 / f64::from(TCP.mss);
        let rate = sent / 1e3 * SAMPLES as f64 / (until - from) as f64;
        let window = windows[flow] as f64 / samples / f64::from(TCP.mss);
        let rtt = window * PACKET as f64 / rate;
        println!("{base:.2} ms, {rtt:.1} ms, {rate:.0} KB/s, {window:.1} packets");
    }
    println!(
        "{:.1} packets queued",
        queued as f64 / samples / PACKET as f64
    );
    Ok(())
}
