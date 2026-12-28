//! RotorNet (Mellette et al., SIGCOMM 2017, figure 8): throughput of rotor switches for traffic
//! between some of the racks, over direct circuits alone and with RotorLB's second hop:
//!   cargo run --release --features mimalloc --example rotornet_2017 -- [racks=16] [rotors=4] [connections=16] [permutation=0] [cycles=20] [seed=1]
//! `connections` pairs of racks, taken at random, have all they can send to each other, or with
//! `permutation=1` every rack to one other. prints the pairs, and how much of the speed of all
//! hosts arrives in the second half of the run

use margay::kernel::{Duration, Parallel, Time};
use margay::model::presets::rotornet_2017::{self as preset, LINK, SLOT};
use margay::model::rotor_lb::{Config, Direct, RotorLb};
use margay::model::{Flow, HostId, Network, Queue, Random, Record, RotorSchedule, SwitchId};
use std::sync::Arc;

mod options;
use options::Options;

type Fail = Box<dyn std::error::Error>;

/// packets of a flow
const FLOW: u64 = 100;

fn main() -> Result<(), Fail> {
    let words: Vec<String> = std::env::args().skip(1).collect();
    let options = Options::new(&words, "racks rotors connections permutation cycles seed")?;
    let racks: u32 = options.number("racks", 16)? as u32;
    let rotors = options.number("rotors", 4)? as u32;
    if rotors == 0 || !racks.is_multiple_of(rotors) || !racks.is_multiple_of(2) {
        return Err("want an even number of racks, and as many matchings on every rotor".into());
    }
    let seed = options.number("seed", 1)?;
    let pairs = match options.number("permutation", 0)? {
        0 => some(racks, options.number("connections", 16)? as usize, seed),
        _ => (0..racks).map(|rack| (rack, (rack + 1) % racks)).collect(),
    };
    let cycle = SLOT * u64::from(racks / rotors);
    let until = cycle * options.number("cycles", 20)?;
    let names = pairs.iter().map(|(from, to)| format!("{from}-{to}"));
    println!("pairs {}", names.collect::<Vec<_>>().join(" "));
    for (name, indirect) in [("one hop", false), ("RotorLB", true)] {
        let config = Config {
            indirect,
            ..preset::ROTOR_LB
        };
        let packets = run((racks, rotors), &pairs, config, until, seed)?;
        let all = LINK.speed.time(1_500 * packets).as_ps() as f64;
        let share = all / (until.as_ps() as f64 / 2.0) / f64::from(racks * rotors);
        println!("{name} {:.2}%", 100.0 * share);
    }
    Ok(())
}

/// as many pairs of racks as `connections`, each once
fn some(racks: u32, connections: usize, seed: u64) -> Vec<(u32, u32)> {
    let pairs = (0..racks).flat_map(|from| (0..racks).map(move |to| (from, to)));
    let mut pairs: Vec<_> = pairs.filter(|(from, to)| from != to).collect();
    let mut random = Random::new(seed, 0, 0);
    for at in 0..connections.min(pairs.len()) {
        let other = at + random.below((pairs.len() - at) as u64) as usize;
        pairs.swap(at, other);
    }
    pairs.truncate(connections);
    pairs.sort_unstable();
    pairs
}

/// the matchings of all rotors change at once. a rack has as many hosts as rotors
fn run(
    (racks, rotors): (u32, u32),
    pairs: &[(u32, u32)],
    config: Config,
    until: Duration,
    seed: u64,
) -> Result<u64, Fail> {
    let mut network = Network::with_program(seed, Direct::default());
    let switches: Vec<SwitchId> = (0..racks).map(|_| network.switch(Duration::ZERO)).collect();
    let queues = [Queue::new(1 << 30); 2];
    // in matching `n` racks meet whose numbers add up to `n`, so that of `racks` matchings a
    // rack has one with itself
    let peer = |matching: u32, rack: u32| (matching + racks - rack) % racks;
    let matching = |matching: u32| {
        let peers = (0..racks).map(|rack| Some(peer(matching, rack)).filter(|peer| *peer != rack));
        peers.collect()
    };
    for rotor in 0..rotors {
        let ocs = network.ocs(preset::RECONFIGURATION);
        for switch in &switches {
            network.fiber(*switch, ocs, LINK, &queues, Duration::ZERO)?;
        }
        let rotation = RotorSchedule {
            first: Time::ZERO + SLOT,
            slot: SLOT,
            matchings: (rotor..racks)
                .step_by(rotors as usize)
                .map(matching)
                .collect(),
        };
        network.rotate(ocs, rotation)?;
    }
    let circuits = Arc::new(network.circuit_schedule());
    for number in 0..racks * rotors {
        let host = RotorLb::new(config, circuits.clone(), Random::new(seed, number, 0));
        let switch = switches[(number / rotors) as usize];
        network.host(switch, LINK, (&queues, &queues), host, ())?;
    }
    network.program(Direct(circuits));
    let most = until.as_ps() / LINK.speed.time(1_500 * FLOW).as_ps() + 1;
    let mut id = 0;
    for _ in 0..most {
        for (from, to) in pairs {
            for host in 0..rotors {
                let flow = Flow {
                    dst: HostId(to * rotors + host),
                    id,
                    size: FLOW * u64::from(config.mss),
                };
                network.start(Time::ZERO, HostId(from * rotors + host), flow)?;
                id += 1;
            }
        }
    }
    let (inputs, _) = network.build()?;
    let mut run = Parallel::new(inputs, 1);
    let mut trace = Vec::new();
    run.run(Time::ZERO + until, &mut trace)?;
    let half = Duration::from_ps(until.as_ps() / 2);
    let mut flows = 0;
    for (time, _, record) in trace {
        match record {
            Record::Transport(_) => flows += u64::from(time - Time::ZERO > half),
            other => return Err(format!("{time:?}: {other:?}").into()),
        }
    }
    Ok(flows * FLOW)
}
