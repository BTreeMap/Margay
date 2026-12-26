//! the Ultra Ethernet transport on a fat tree, with uet-htsim's numbers and its
//! connection matrices:
//!   cargo run --release --example ue_1_1 -- 4 one.cm [seed=1] [gbps=100] [cc=nscc] [spraying=recycle] [evs=64] [ack=16128] [slow=0] [trim=1] [reordering=0] [threads=1]
//! prints when each flow was acknowledged in full, as uet-htsim's htsim_uec does. `cc` is
//! nscc, rccc or both, there -sender_cc_only, -receiver_cc_only and neither. `spraying` is oblivious, bitmap or recycle, which is that
//! simulator's `mixed`, or reps. `evs`: how many entropy values a flow has. `ack`: bytes of
//! payload after which a receiver ACKs. `slow`: that many core switches send to the first pod
//! at a quarter of the speed. `trim=0`: switches drop, and queues hold 5 BDP. `reordering`: the
//! reordering window in microseconds, and 0 for none.
//! any number of threads gives the same lines

use margay::kernel::{Duration, Parallel, Time};
use margay::model::presets::uet_htsim_65ea315::{self, HEADER, HOP, MSS};
use margay::model::uet::{self, EarlyLoss, Spraying};
use margay::model::{
    Arrivals, Device, FatTree, Flow, Link, Loss, MarkAt, Marking, Network, Queue, Random, Record,
    Speed, Trim, Uet,
};
use std::error::Error;

/// a full packet
const PACKET: u64 = (MSS + HEADER) as u64;
/// links of a longest path in a fat tree
const DIAMETER: u64 = 6;

const HOST: [Queue; 2] = [Queue::new(u64::MAX); 2];

/// trimmed, dropped and marked by the switches
fn counted<'a>(nodes: impl Iterator<Item = &'a Device<Uet>>) -> (u64, u64, u64) {
    let ports = nodes
        .filter(|node| node.host().is_none())
        .flat_map(Device::ports);
    ports.fold((0, 0, 0), |(trimmed, dropped, marked), port| {
        let counters = port.counters();
        (
            trimmed + counters.trimmed,
            dropped + counters.dropped,
            marked + counters.marked,
        )
    })
}

fn main() -> Result<(), Box<dyn Error>> {
    let args: Vec<String> = std::env::args().collect();
    let [_, k, matrix, rest @ ..] = &args[..] else {
        return Err(
            "usage: ue_1_1 <k> <connection matrix> [seed=1] [gbps=100] [cc=nscc] \
                    [spraying=recycle] [evs=64] [ack=16128] [slow=0] [trim=1] \
                    [reordering=0] [threads=1]"
                .into(),
        );
    };
    let word = |name: &str| {
        rest.iter()
            .find_map(|word| word.strip_prefix(name)?.strip_prefix('='))
    };
    let option = |name: &str, default: u64| word(name).map_or(Ok(default), str::parse);
    let (seed, trimming) = (option("seed", 1)?, option("trim", 1)? != 0);
    let speed = Speed::gbps(option("gbps", 100)?);
    let (nscc, rccc) = match word("cc") {
        None | Some("nscc") => (true, false),
        Some("rccc") => (false, true),
        Some("both") => (true, true),
        Some(other) => return Err(format!("cc={other}: nscc, rccc or both").into()),
    };
    // no preamble or IFG and no switch latency, as there
    let link = Link {
        speed,
        preamble: 0,
        ifg: 0,
        delay: HOP,
        loss: Loss::None,
    };
    // what main_uec.cpp calls network_max_unloaded_rtt: a packet and its ACK over the
    // longest path, serialized at every hop
    let base_rtt = (HOP * 2 + speed.time(PACKET) + speed.time(HEADER.into())) * DIAMETER;
    // in whole packets: the BDP, a queue of 1 BDP with trimming and 5 without, and
    // marking from 0.2 to 0.8 BDP
    let bdp = (base_rtt.as_ps() / speed.byte().as_ps()).div_ceil(PACKET);
    let queue = bdp * if trimming { 1 } else { 5 } * PACKET;
    let marking = Marking {
        kmin: (bdp * 2).div_ceil(10) * PACKET,
        kmax: (bdp * 8).div_ceil(10) * PACKET,
        pmax: Marking::ALWAYS,
        at: MarkAt::Dequeue,
        last_hop: !rccc,
    };
    let trim = trimming.then_some(Trim {
        bytes: HEADER,
        class: 0,
        newest: true,
        last_hop: true,
    });
    let queues = [
        Queue::new(2 * queue),
        Queue {
            marking: Some(marking),
            trim,
            ..Queue::new(queue)
        },
    ];
    let spraying = match word("spraying") {
        None | Some("recycle") => Spraying::Recycle,
        Some("bitmap") => Spraying::Bitmap,
        Some("oblivious") => Spraying::Oblivious,
        Some("reps") => uet_htsim_65ea315::REPS,
        Some(other) => {
            return Err(format!("spraying={other}: oblivious, bitmap, recycle or reps").into());
        }
    };
    let reordering = Duration::from_us(option("reordering", 0)?);
    let base = uet_htsim_65ea315::uet(speed, base_rtt, queue, trimming);
    let config = uet::Config {
        nscc: base.nscc.filter(|_| nscc),
        rccc: rccc.then_some(uet_htsim_65ea315::rccc(speed, base_rtt)),
        spraying,
        evs: option("evs", base.evs.into())? as u16,
        ack_gen_trigger: option("ack", base.ack_gen_trigger.into())? as u32,
        early_loss: (reordering > Duration::ZERO).then_some(EarlyLoss {
            reordering_window: reordering,
            tail_loss_time: reordering,
        }),
        ..base
    };
    let mut network = Network::new(seed);
    let host = |number| (Uet::new(config, Random::new(seed, number, 0)), Arrivals);
    let k: u32 = k.parse()?;
    let tree = FatTree::new(
        &mut network,
        k,
        (Duration::ZERO, link),
        (&queues, &HOST),
        host,
    )?;
    // from the first core switches down to the first pod
    for core in tree.cores.iter().take(option("slow", 0)? as usize) {
        network.link_from((*core, 0))?.speed = Speed::per_byte(speed.byte() * 4);
        for queue in network.queues_from((*core, 0))? {
            queue.size /= 4;
            if let Some(marking) = &mut queue.marking {
                (marking.kmin, marking.kmax) = (marking.kmin / 4, marking.kmax / 4);
            }
        }
    }

    // lines of htsim's format: "7->5 id 1 start 0 size 2000000", start in microseconds
    let mut flows = Vec::new();
    for line in std::fs::read_to_string(matrix)?
        .lines()
        .filter(|line| line.contains("->"))
    {
        let words: Vec<&str> = line.split_whitespace().collect();
        let (from, to) = words[0].split_once("->").ok_or("a flow is from->to")?;
        let after = |name| {
            words
                .iter()
                .position(|word| *word == name)
                .map(|at| words[at + 1])
        };
        let (from, to): (u32, u32) = (from.parse()?, to.parse()?);
        let start: f64 = after("start").ok_or("no start")?.parse()?;
        let flow = Flow {
            dst: tree.hosts[to as usize],
            id: flows.len() as u32,
            size: after("size").ok_or("no size")?.parse()?,
        };
        let start = Time::ZERO + Duration::from_ps((start * 1e6) as u64);
        network.start(start, tree.hosts[from as usize], flow)?;
        flows.push((from, to));
    }

    let inputs = network.build()?.inputs;
    let mut trace = Vec::new();
    let mut run = Parallel::with_checksum(inputs, option("threads", 1)? as usize);
    run.run(Time::MAX, &mut trace)?;
    let (trimmed, dropped, marked) = counted(run.nodes());
    for (time, _, record) in &trace {
        if let Record::Transport(done) = record {
            let (from, to) = flows[done.flow as usize];
            let micros = time.as_ps() as f64 / 1e6;
            println!(
                "uet::Flow uet_{from}_{to} finished at {micros:.3} sent again {} trimmed {} \
                 missed {} timeouts {}",
                done.retransmits, done.trimmed, done.missed, done.timeouts
            );
        }
    }
    let (events, checksum) = (run.delivered(), run.checksum().ok_or("no checksum")?);
    println!(
        "flows {} trimmed {trimmed} dropped {dropped} marked {marked} events {events} checksum {checksum}",
        flows.len()
    );
    Ok(())
}
