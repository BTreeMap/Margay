//! four DCTCP flows across a leaf-spine fabric at 10 Gb/s: their flow completion times

use margay::kernel::{Sequential, Time};
use margay::model::presets::ieee_802_3dj_2026::ethernet;
use margay::model::presets::{dctcp_2010, tomahawk_ultra_bcm78920};
use margay::model::tcp::{self, Algorithm, Config, Tcp};
use margay::model::{Arrivals, Flow, LeafSpine, Network, Queue, Record, cable};
use std::error::Error;

fn main() -> Result<(), Box<dyn Error>> {
    let queue = [Queue {
        size: 1 << 20,
        marking: Some(dctcp_2010::MARKING_10G),
        trim: None,
    }];
    let dctcp = Config::new(dctcp_2010::MIN_RTO, Some(dctcp_2010::DCTCP));
    let mut network = Network::new(1);
    let (leaves, spines, hosts_per_leaf) = (2, 2, 4);
    let fabric = LeafSpine::new(
        &mut network,
        (leaves, spines, hosts_per_leaf),
        (
            tomahawk_ultra_bcm78920::LATENCY,
            ethernet(10, cable(2)),
            ethernet(10, cable(50)),
        ),
        (&queue, &queue),
        |_| (Tcp::new(dctcp, Algorithm::RENO), Arrivals),
    )?;
    // each host of the first leaf sends 10 MB to a host of the second
    for host in 0..4 {
        // the id of a TCP flow is its entropy value: what the leaf hashes to pick a spine
        let flow = Flow {
            dst: fabric.hosts[4 + host],
            id: host as u32,
            size: 10_000_000,
        };
        network.start(Time::ZERO, fabric.hosts[host], flow)?;
    }

    let mut run = Sequential::new(network.build()?.inputs);
    let mut trace = Vec::new();
    run.run(Time::MAX, &mut trace)?;
    for (_, _, record) in trace {
        match record {
            Record::Transport(tcp::Record::Done { dst, fct, .. }) => {
                let ms = fct.as_ps() as f64 / 1e9;
                println!("flow to host {}: FCT {ms:.3} ms", dst.0);
            }
            Record::Transport(tcp::Record::CwndReduced { .. }) => {}
            other => println!("{other:?}"),
        }
    }
    println!("{} events", run.delivered());
    Ok(())
}
