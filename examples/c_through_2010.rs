//! a TCP flow between two racks that a circuit joins every other second (Wang et al.,
//! c-Through, SIGCOMM 2010, Figure 5):
//!   cargo run --release --example c_through_2010 [-- voq window seconds every]
//! CUBIC from a host at 1 Gb/s. the packet switches between the racks have 100 Mb/s, and a
//! circuit has 1 Gb/s after 10 ms without light. a ToR queues `voq` kB for the other rack,
//! and the receiver has a window of `window` kB. prints the goodput of every `every` ms, in
//! Mb/s, for the first `seconds`. then come the time from the first circuit to 900 Mb/s, and
//! that from its end until the goodput since then is 90 Mb/s for good

use margay::kernel::{Duration, Parallel, Time};
use margay::model::presets::bbr_2016;
use margay::model::presets::c_through_2010::{HOST, PACKET, PERIOD, RECONFIGURATION};
use margay::model::presets::rfc_9438::CUBIC;
use margay::model::program::demand::{self, DemandAware, Rack, Start};
use margay::model::tcp::{self, Segment, Tcp};
use margay::model::{Flow, HostId, Link, LossModel, Network, Queue, Record, Speed, WhileDown};
use std::error::Error;
use std::sync::Arc;

const DRAIN: Duration = Duration::from_ms(1);

/// the two racks are joined, and in the next period they are not
fn in_turn(_: &[Arc<[u64]>], circuits: &[Option<u32>]) -> Vec<Option<u32>> {
    match circuits[0] {
        None => vec![Some(1), Some(0)],
        Some(_) => vec![None, None],
    }
}

fn main() -> Result<(), Box<dyn Error>> {
    let mut arguments = std::env::args()
        .skip(1)
        .map(|argument| argument.parse::<u64>());
    let mut next = |default| arguments.next().unwrap_or(Ok(default));
    let (voq_size, window) = (next(256)? * 1_000, next(1_000)? as u32 * 1_000);
    let (seconds, every) = (next(4)?.max(3), next(1)?);
    let link = |speed: Speed| Link {
        speed,
        preamble: 8,
        ifg: 12,
        delay: Duration::from_us(25),
        loss: LossModel::None,
    };
    let queue = [Queue::new(1 << 30)];
    let tcp = tcp::Config {
        receive_window: Some(window / bbr_2016::TCP.mss),
        ..bbr_2016::TCP
    };
    let mut demand = demand::Config {
        controller: (0, 2),
        racks: Vec::new(),
        period: PERIOD,
        drain: DRAIN,
        voq_size,
        class: 0,
        matching: in_turn,
    };
    let program: DemandAware<Segment> = DemandAware::new(demand.clone());
    let mut network = Network::with_program(1, program);
    let ocs = network.ocs(RECONFIGURATION);
    network.detect_loss_of_signal(ocs, WhileDown::Hold)?;
    let controller = network.switch(Duration::ZERO);
    let core = network.switch(Duration::ZERO);
    for at in 0..2 {
        let rack = network.switch(Duration::ZERO);
        network.host(rack, link(HOST), (&queue, &queue), Tcp::new(tcp, CUBIC), ())?;
        network.link(controller, rack, link(HOST), &queue)?;
        let there = network.fiber(rack, ocs, link(HOST), &queue, Duration::ZERO)?;
        network.link(rack, core, link(PACKET), &queue)?;
        demand.racks.push(Rack {
            switch: rack.0,
            control: (1, at),
            fiber: (2, there),
            uplink: Some(3),
        });
        network.program_input(Time::ZERO, rack, Start)?;
    }
    network.management_link(controller, ocs, link(HOST))?;
    network.program_input(Time::ZERO, controller, Start)?;
    network.program(DemandAware::new(demand));
    let flow = Flow {
        dst: HostId(1),
        id: 0,
        size: 1 << 40,
    };
    network.start(Time::ZERO, HostId(0), flow)?;
    let (inputs, nodes) = network.build()?;
    let mut run = Parallel::new(inputs, 1);
    let every = Duration::from_ms(every);
    let (mut now, mut before, mut drops) = (Time::ZERO, 0, 0);
    let mut rates = Vec::new();
    while now < Time::ZERO + Duration::from_s(seconds) {
        now = now + every;
        let mut trace = Vec::new();
        run.run(now, &mut trace)?;
        drops += trace
            .iter()
            .filter(|(_, _, record)| matches!(record, Record::Loss(_)))
            .count();
        let host = run.node(nodes.hosts[0]).host().ok_or("a host")?;
        let done = host.transport().snd_una(0).ok_or("a flow")?;
        let rate = (done - before) as f64 * 8e6 / every.as_ps() as f64;
        rates.push(rate);
        println!("{:.3} {rate:.1}", now.as_ps() as f64 / 1e12);
        before = done;
    }
    let per_second = (Duration::from_s(1).as_ps() / every.as_ps()) as usize;
    let light = PERIOD + DRAIN + RECONFIGURATION;
    let lit = (light.as_ps() / every.as_ps()) as usize;
    let fast = rates[lit..].iter().position(|rate| *rate >= 900.0);
    let ms = |steps: usize| (every * steps as u64).as_ps() as f64 / 1e9;
    let since = rates[2 * per_second..3 * per_second].iter();
    let means = since.scan((0.0, 0.0), |(sum, count), rate| {
        (*sum, *count) = (*sum + rate, *count + 1.0);
        Some(*sum / *count)
    });
    let means: Vec<f64> = means.collect();
    let steady = means.iter().rposition(|mean| *mean < 90.0);
    let steady = steady.map_or(0, |at| at + 1);
    println!(
        "{:.0} ms to 900 Mb/s, {:.0} ms back to 90 Mb/s, {drops} packets dropped",
        fast.map_or(f64::NAN, ms),
        ms(steady)
    );
    Ok(())
}
