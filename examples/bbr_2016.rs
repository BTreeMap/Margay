//! BBR (Cardwell et al., ACM Queue 2016) over one bottleneck, alone, beside its own kind and
//! beside CUBIC or Reno:
//!   cargo run --release --example bbr_2016 -- [cc=bbr] [mbps=100] [rtt=100] [queue=2000] [loss=0] [flows=1] [apart=0] [others=0] [other=cubic] [seconds=60] [from=0] [every=0] [seed=1]
//! `rtt` is the propagation delay both ways in milliseconds and `queue` the room at the
//! bottleneck in packets. `loss` packets in a million are lost on it at random. there are
//! `flows` flows under `cc` and then `others` under `other`, and flow `n` starts after
//! `n * apart` milliseconds. prints the goodput of each flow after the first `from` seconds.
//! with `every=200` it first prints a line every 200 ms: seconds, then for each flow its
//! goodput since the last line in Mb/s and cwnd in segments, and then the queue in packets.
//! the hosts have 1 Gb/s and a quarter of the delay each, as in tcp-bbr-example.cc of ns-3

use margay::kernel::{Duration, Parallel, Time};
use margay::model::presets::bbr_2016::{BBR, TCP};
use margay::model::presets::rfc_9438::CUBIC;
use margay::model::tcp::{Algorithm, Tcp};
use margay::model::{Arrivals, Built, Device, Flow, HostId, Link, Loss, Network, Queue, Speed};
use std::error::Error;

fn main() -> Result<(), Box<dyn Error>> {
    let arguments: Vec<String> = std::env::args().skip(1).collect();
    let text = |name: &str| {
        let found = arguments
            .iter()
            .find_map(|argument| argument.split_once('=').filter(|(key, _)| *key == name));
        found.map(|(_, value)| value)
    };
    let known = [
        "cc", "mbps", "rtt", "queue", "loss", "flows", "apart", "others", "other", "seconds",
        "from", "every", "seed",
    ];
    if let Some(wrong) = arguments.iter().find(|argument| {
        !argument
            .split_once('=')
            .is_some_and(|(key, _)| known.contains(&key))
    }) {
        return Err(format!("{wrong}: not one of {}", known.join("=, ")).into());
    }
    let option = |name: &str, default: u64| text(name).map_or(Ok(default), str::parse);
    let congestion = |name: &str, default: &str| match text(name).unwrap_or(default) {
        "bbr" => Ok(BBR),
        "cubic" => Ok(CUBIC),
        "reno" => Ok(Algorithm::RENO),
        other => Err(format!("{name}={other}: bbr, cubic or reno")),
    };
    let (own, other) = (congestion("cc", "bbr")?, congestion("other", "cubic")?);
    let rtt = Duration::from_ms(option("rtt", 100)?);
    let quarter = Duration::from_ps(rtt.as_ps() / 8);
    let seconds = Duration::from_s(option("seconds", 60)?);
    let link = |speed, delay, loss| Link {
        speed,
        preamble: 0,
        ifg: 0,
        delay,
        loss,
    };
    let lost = match option("loss", 0)? {
        0 => Loss::None,
        ppm => Loss::Bernoulli(((ppm << 32) / 1_000_000) as u32),
    };
    let slow = Speed::per_byte(Duration::from_ps(8_000_000 / option("mbps", 100)?));
    let config = TCP;
    let packet = u64::from(config.mss + config.header);
    let room = |packets: u64| [Queue::new(packets * packet)];
    let mut network = Network::new(option("seed", 1)?);
    let [near, far] = [(); 2].map(|_| network.switch(Duration::ZERO));
    let bottleneck = [
        link(slow, quarter * 2, lost),
        link(slow, quarter * 2, Loss::None),
    ];
    network.link(near, far, bottleneck, &room(option("queue", 2_000)?))?;
    let edge = link(Speed::gbps(1), quarter, Loss::None);
    let flows = option("flows", 1)? as u32;
    let all = flows + option("others", 0)? as u32;
    let mut senders = Vec::new();
    for id in 0..all {
        let mut host = |switch| {
            let tcp = Tcp::new(config, if id < flows { own } else { other });
            network.host(
                switch,
                edge,
                (&room(1 << 20), &room(1 << 20)),
                tcp,
                Arrivals,
            )
        };
        let (from, dst) = (host(near)?, host(far)?);
        let flow = Flow {
            dst,
            id,
            size: 1 << 50,
        };
        let at = Time::ZERO + Duration::from_ms(option("apart", 0)?) * u64::from(id);
        network.start(at, from, flow)?;
        senders.push(from);
    }
    let Built {
        inputs,
        hosts,
        switches,
        ..
    } = network.build()?;
    let mut run = Parallel::new(inputs, 1);
    // bytes of each flow acknowledged, and its cwnd in segments
    let flows = |run: &Parallel<Device<Tcp>>| -> Vec<(u64, f64)> {
        let of = |(id, sender): (usize, &HostId)| {
            let host = run.node(hosts[sender.0 as usize]).host()?;
            let tcp = host.transport();
            let cwnd = tcp.cwnd(id as u32)? as f64 / f64::from(config.mss);
            Some((tcp.snd_una(id as u32)?, cwnd))
        };
        let flows = senders.iter().enumerate();
        flows.map(|flow| of(flow).unwrap_or_default()).collect()
    };
    let mbps = |bytes: u64, time: Duration| bytes as f64 * 8e6 / time.as_ps() as f64;
    let every = Duration::from_ms(option("every", 0)?);
    let (from, end) = (
        Time::ZERO + Duration::from_s(option("from", 0)?),
        Time::ZERO + seconds,
    );
    let (mut now, mut before, mut start) = (Time::ZERO, flows(&run), flows(&run));
    while now < end {
        let next = if now < from { from } else { end };
        now = if every > Duration::ZERO {
            next.min(now + every)
        } else {
            next
        };
        run.run(now, &mut ())?;
        let seen = flows(&run);
        if now == from {
            start.clone_from(&seen);
        }
        if every > Duration::ZERO {
            print!("{:.3}", now.as_ps() as f64 / 1e12);
            for ((done, cwnd), (before, _)) in seen.iter().zip(&before) {
                print!(" {:.3} {cwnd:.2}", mbps(done - before, every));
            }
            // the first port of the first switch is the bottleneck
            let queue = run.node(switches[0][0]).port(0).queue_length();
            println!(" {}", queue / packet);
        }
        before = seen;
    }
    for (id, ((done, _), (start, _))) in before.iter().zip(&start).enumerate() {
        println!("flow {id}: {:.3} Mb/s", mbps(done - start, end - from));
    }
    Ok(())
}
