# margay

A deterministic packet-level network simulator in Rust, for research on datacenter transports and fabrics.

A run is a function of its inputs. The sequential executor defines the order of events, and the parallel executor delivers the same events in the same order on any number of threads. CI checks that a run has one checksum on x86-64 and on ARM64. Each model is compared with a published result before it is relied on.

margay is early: the interfaces change until 0.1.0, and seven published results are reproduced so far.

## Example

Four DCTCP flows of 10 MB cross a leaf-spine fabric at 10 Gb/s, with the marking threshold and the sender of the DCTCP paper.

```rust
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
```

```console
$ cargo run --release --example dctcp_leaf_spine
flow to host 4: FCT 16.452 ms
flow to host 5: FCT 16.452 ms
flow to host 6: FCT 16.667 ms
flow to host 7: FCT 16.667 ms
253546 events
```

ECMP puts two flows on each uplink, so each gets 5 Gb/s.

## Results reproduced

The table gives each published result, what margay gets, and what it was compared with. [reproductions.md](https://github.com/BTreeMap/Margay/blob/main/docs/reproductions.md) has the scenarios, the commands and the differences traced to their causes.

| Result | margay | Compared with |
| --- | --- | --- |
| Ultra Ethernet with NSCC: flow completion times under incast and permutation (UE 1.1) | ranges over four seeds overlap in twelve cases, in a third to a fifth of the run time | uet-htsim, the consortium's simulator, on the same flows |
| MRC with failed ports, switches and paths (Araujo et al., 2026) | the same share of throughput lost for each, and none for failures between switches | the measurements in the paper |
| NDP flow completion times (Handley et al., SIGCOMM 2017) | within 0.5%, in a seventh to a quarter of the run time | htsim on the same flows |
| DCTCP queue length at 2 to 40 flows (Alizadeh et al., SIGCOMM 2010) | peak within 1 packet of the paper's analysis, within 3 of ns-3 | the analysis, and ns-3.49, which runs 45 to 56 times longer |
| DCTCP throughput over two bottlenecks (same paper, testbed) | within 2.6% with a minimum cwnd of 2 segments | the testbed figures in the paper |
| TCP throughput against loss rate (Mathis et al., 1997) | 1.3% to 2.3% below the paper's constants at a loss rate of 1 in 10,000 | the constants the paper derives |
| CUBIC's average window against loss rate (RFC 9438) | follows the RFC's window function from loss to loss within 2%; as Reno, within 4% of margay's Reno | the function and the tables of RFC 9438 |
| Link utilization with small buffers (Appenzeller et al., SIGCOMM 2004) | within 0.6 points in all 16 rows of the paper's table | the paper's table and ns-2.35 |

## What it models

- Links with a speed, a propagation delay, Ethernet preamble and IFG, and loss. A link or a switch can go down and come back at set times.
- Egress ports with one queue per traffic class, strict priority, ECN marking by Kmin, Kmax and Pmax at enqueue or at dequeue, tail drop, and packet trimming.
- Switches with ECMP on an entropy value or source routing, store-and-forward or cut-through, and a switch latency.
- Optical circuit switches with a reconfiguration delay and a receiver lock time. Routes do not yet follow the circuits.
- Hosts with one port on each of several planes, as in the multi-plane networks of the MRC paper.
- Transports: Ultra Ethernet's with NSCC, which sprays each connection over many paths, and MRC's use of it, which leaves a path or a port that fails. TCP NewReno with the RTO of RFC 6298, with Reno or CUBIC (RFC 9438) as its congestion control, and DCTCP as its paper, Linux 6.18 or ns-3.49 has it. NDP as htsim has it. An open-loop sender.
- Applications above any transport: open-loop flow arrivals, and a ring all-reduce whose steps wait for each other.
- Topologies and workloads: leaf-spine in one plane or several, fat tree, Poisson flow arrivals from published flow size distributions.
- Presets: every value taken from a paper, a kernel, a standard or a chip is named for its source, such as `dctcp_2010` or `linux_6_18`, with a note that says where it was read ([presets](https://github.com/BTreeMap/Margay/tree/main/src/model/presets)).

## Speed

On a fabric of 8,192 hosts at 800 Gb/s, margay takes 341 ns per packet per hop on one thread and 110 ns on two, on a cloud machine with two cores. A program written by hand for that one network takes 28 ns. [performance.md](https://github.com/BTreeMap/Margay/blob/main/docs/performance.md) has the method and the other sizes.

## Not there yet

- Rate-based transports, such as DCQCN, HPCC and Swift, and the telemetry they read.
- Routes that change during a run, and a controller for optical circuit switches. Until then a design whose paths follow its circuits, such as Opera, cannot run.
- PFC, credit-based flow control and shared switch buffers.
- Proofs. The kernel is written to be proved with Verus, and nothing is proved today.

[design.md](https://github.com/BTreeMap/Margay/blob/main/docs/design.md) defines the terms and says what is built and why. [roadmap.md](https://github.com/BTreeMap/Margay/blob/main/docs/roadmap.md) says what 0.1.0 means.

## License

MIT
