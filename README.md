# margay

A deterministic packet-level network simulator in Rust, for research on datacenter transports and fabrics.

A run gives the same events in the same order on any number of threads, which CI checks on x86-64 and on ARM64. One part of that is [proved](https://github.com/BTreeMap/Margay/blob/main/docs/design.md#proofs), of the code that runs: with several threads or one, no message comes late for its node. A run can be copied at any time, so a network is warmed up once for many cases that differ in what follows. The models have been compared with twenty-six papers and standards so far, where possible against the simulators of their authors on the same flows.

margay is early: the interfaces change until 0.1.0.

## What it models

- Ultra Ethernet's transport (UE 1.1) with NSCC and with receiver credit (RCCC), packet trimming, and packet spraying by entropy value, REPS among the ways to do it. MRC, which leaves a path or a port that fails.
- RoCEv2 with go-back-N and with HPCC, DCQCN, TIMELY, DCTCP, PowerTCP or Swift. NDP and Homa.
- TCP with Reno, CUBIC, DCTCP, Vegas or BBR in versions 1 and 3, with NewReno or with SACK and RACK-TLP, with pacing, and with pFabric's priorities. TDTCP, with a window for each of several networks that take turns.
- Switches with ECMP, source routing or packet spraying, store-and-forward or cut-through. Ports with traffic classes by strict priority or deficit round robin, ECN, trimming and queues by rank. Shared buffers with dynamic thresholds, PFC, and the credit-based flow control of UE 1.1. Links with random loss, and link layer retry.
- Programs in switches: telemetry in packets, CSIG of UE 1.1, which reaches the sender with the ACK, forwarding with state such as CONGA, LetFlow and DRILL, packets held back, and messages from switch to switch.
- Optical circuit switches with a reconfiguration delay and a receiver lock time: over a schedule, with routes that follow it as in Opera, or by demand, with a controller that racks report to, beside packet switches or without.
- Hosts with a port on each of several planes, and links and switches that fail.
- Leaf-spine fabrics in one plane or several, fat trees, and topologies from the files of the HPCC authors' simulator. Flow arrivals from published size distributions, connection matrices as htsim reads them, and a ring all-reduce.
- Training workloads: [ASTRA-sim](https://github.com/astra-sim/astra-sim) runs on margay through its [interface in C](https://github.com/BTreeMap/Margay/tree/main/bindings).
- Presets for all of these: each is named for the paper, standard, kernel or chip its values come from, with a note that says where they were read ([presets](https://github.com/BTreeMap/Margay/tree/main/src/model/presets)).

## Example

Four DCTCP flows of 10 MB cross a leaf-spine fabric at 10 Gb/s, with the marking threshold and the sender of the DCTCP paper.

```rust
use margay::kernel::{Parallel, Time};
use margay::model::presets::ieee_802_3dj_2026::ethernet;
use margay::model::presets::{dctcp_2010, tomahawk_ultra_bcm78920};
use margay::model::tcp::{self, Algorithm, Config, Tcp};
use margay::model::{Flow, LeafSpine, Network, Queue, Record, cable};
use std::error::Error;

fn main() -> Result<(), Box<dyn Error>> {
    let queue = [Queue { marking: Some(dctcp_2010::MARKING_10G), ..Queue::new(1 << 20) }];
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
        // DCTCP at every host, and no application above it
        |_| (Tcp::new(dctcp, Algorithm::RENO), ()),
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

    // on one thread. more give the same run
    let (inputs, _) = network.build()?;
    let mut run = Parallel::new(inputs, 1);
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
    println!("{} events", run.events());
    Ok(())
}
```

```console
$ cargo run --release --features mimalloc --example dctcp_leaf_spine
flow to host 4: FCT 16.452 ms
flow to host 5: FCT 16.452 ms
flow to host 6: FCT 16.667 ms
flow to host 7: FCT 16.667 ms
253546 events
```

ECMP puts two flows on each uplink, so each gets 5 Gb/s.

## Results reproduced

The table shows how close margay comes to some of the results it has been compared with. [reproductions](https://github.com/BTreeMap/Margay/tree/main/reproductions) has all of them, with the scenarios, the commands and the differences traced to their causes.

| Result | Difference | Compared with |
| --- | --- | --- |
| Ultra Ethernet with NSCC, flow completion times (FCT) under incast and permutation | none beyond that between seeds, in twelve cases | uet-htsim |
| Ultra Ethernet with RCCC, median and last FCT | less than 1% between the ranges over four seeds, in nine cases | uet-htsim |
| REPS around slow links, median FCT on 1,024 hosts | 0.3% | uet-htsim |
| MRC with failed ports, switches and paths | the same share of throughput lost | the measurements in its paper |
| HPCC, DCQCN, TIMELY and DCTCP over RoCEv2, mean FCT slowdown on 320 hosts | 3% | the ns-3 of the HPCC authors |
| A victim flow under PFC at 40 Gb/s, median throughput | 9.3 Gb/s for 10, and 4.7 Gb/s for 4.5 | the testbed of the DCQCN paper |
| Opera, mean FCT on 648 hosts | 3% | the simulator of its authors |
| CUBIC, and reTCP with room made ahead, on a circuit of 180 us in every 4.8 ms: share of the circuit in use | 6 points in nineteen cases, 11 at most in five | the testbed of the reTCP paper |
| TDTCP, a window for each of two networks: throughput over that of CUBIC | 26% for 24% | the testbed of its paper |
| CONGA, LetFlow and DRILL, mean FCT | 4% in twelve cases of fourteen, 9% in two | the ns-3 of the Hermes authors |
| pFabric, mean FCT on 144 hosts | 0.2% | the simulator of the pHost authors |
| NDP, FCT | 0.5% | htsim |
| Homa, mean completion time of the messages of five workloads on 144 hosts | 0.5% in three, 1.2% in two | the simulator of its authors |
| Swift, FCT of each flow, on average over a permutation of 1,024 hosts and over incasts | 0.3%, and 1.6% | htsim with two errors corrected |
| DCTCP, peak queue | 1 packet, and 3 | the analysis in its paper, and ns-3.49 |
| BBR version 3 beside CUBIC, Jain's index for seven buffer sizes | 0.08 for six, 0.12 for one | a testbed with Linux (Zeynali et al., PAM 2024) |

## Speed

On a leaf-spine fabric of 8,192 hosts at 800 Gb/s margay takes 114 ns per packet and link on one thread and 64 ns on two, on a cloud machine with two cores. A program written by hand for that one fabric takes 25 ns.

The table shows how many times as long other simulators take for the same flows, with one thread each on one machine.

| Simulator | Scenario | Its time over margay's |
| --- | --- | --- |
| uet-htsim | Ultra Ethernet with NSCC on up to 1,024 hosts | 4 to 6 |
| htsim | NDP on 432 hosts | 4 to 7 |
| htsim | Swift on up to 1,024 hosts | 3 to 17 |
| the ns-3 of the HPCC authors | RoCEv2 on 320 hosts | 16 to 24 |
| the ns-3 of the Hermes authors | DCTCP with CONGA, LetFlow, DRILL or ECMP | 40 to 47 |
| ns-3.49 | DCTCP through one link | 50 to 57 |
| the simulator of the Opera authors | Opera on 648 hosts | 2 to 10 |
| the simulator of the pHost authors | pFabric on 144 hosts | 2 to 3 |
| the simulator of the Homa authors, on OMNeT++ | Homa on 144 hosts | 75 to 94 |
| ns-2.35 | hundreds of TCP flows through one link | 3 to 4 |
| the ns-3 of ASTRA-sim | collectives of 1 MB on 4 to 16 of 128 hosts | 67 to 89 |

[performance.md](https://github.com/BTreeMap/Margay/blob/main/docs/performance.md) has the method and the other sizes.

## Not there yet

- MPTCP, IRN and ExpressPass.
- Proofs of the rest of the kernel. That every event is delivered once and in order is tested.

[design.md](https://github.com/BTreeMap/Margay/blob/main/docs/design.md) defines the terms and says what is built and why. [roadmap.md](https://github.com/BTreeMap/Margay/blob/main/docs/roadmap.md) says what 0.1.0 means.

## License

MIT
