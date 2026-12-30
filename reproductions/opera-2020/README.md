# Opera

[Opera](https://www.usenix.org/conference/nsdi20/presentation/mellette) (Mellette et al., NSDI 2020) connects racks with rotor switches, optical circuit switches that cycle through a fixed set of matchings. They reconfigure one at a time, so at any moment the circuits of the others form an expander, and short flows cross it in several hops without waiting for a direct circuit. Bulk flows wait for one and take a single hop. We run the authors' web search flows in margay and in their simulator on the same paths. The median flow completion time (FCT) differs by at most 2% and the mean by at most 3% at 1%, 5% and 10% load. A shuffle of 416,016 bulk flows takes 64.3 ms in margay and 64.6 ms in the authors' published output.

## Setup

The network has 648 hosts in 108 racks at 10 Gb/s and 6 rotors, with 500 ns between racks. A rotor reconfigures every 363 µs and is dark for 10 µs of that. The schedule repeats after 6.534 ms. All flows use NDP with an initial window of 20 packets and queues of 8. They come from the authors' files for Figure 9: web search sizes with Poisson arrivals. The topology file has one path per pair of racks and time slice, and both simulators use it (`paths=1` in margay).

The reference is [opera-sim](https://github.com/TritonNetworking/opera-sim) at commit `c0986138`, which is based on htsim, with the settings of its script for Figure 9. [opera-sim.sh](opera-sim.sh) applies [opera-sim.patch](opera-sim.patch) and runs it. margay is `examples/opera_2020.rs` with the preset [`opera-sim-c098613`](../../src/model/presets/opera-sim-c098613.md). The ToR writes the current time slice into a packet, and every switch on its way uses the routes of that slice. No packet met a dark circuit in margay.

## Results

The table shows the FCT in µs of the flows that completed in both simulators. The last column is the median over flows of the FCT in margay over that in opera-sim.

| Load | Flow size | Flows | Mean, opera-sim | margay | 99th percentile, opera-sim | margay | Median ratio |
| --- | --- | --- | --- | --- | --- | --- | --- |
| 1% | up to 10 kB | 136 | 16.6 | 16.6 | 48.0 | 40.2 | 1.000 |
| | to 100 kB | 325 | 53.0 | 52.8 | 133.6 | 125.9 | 1.000 |
| | to 1 MB | 148 | 403.7 | 403.3 | 675.3 | 669.5 | 1.000 |
| | above | 266 | 5,045.9 | 5,046.5 | 26,197.6 | 26,199.7 | 1.000 |
| 5% | up to 10 kB | 304 | 25.2 | 25.5 | 100.0 | 94.1 | 1.000 |
| | to 100 kB | 827 | 78.6 | 78.4 | 215.8 | 252.3 | 1.000 |
| | to 1 MB | 358 | 573.2 | 569.8 | 1,503.6 | 1,484.1 | 0.997 |
| | above | 635 | 6,575.9 | 6,513.0 | 35,132.8 | 34,944.6 | 0.996 |
| 10% | up to 10 kB | 667 | 47.7 | 46.8 | 172.7 | 202.4 | 0.995 |
| | to 100 kB | 1,772 | 135.4 | 134.4 | 403.7 | 427.6 | 1.000 |
| | to 1 MB | 718 | 1,008.2 | 974.9 | 2,958.4 | 2,779.1 | 0.991 |
| | above | 1,177 | 10,173.2 | 9,881.6 | 52,002.5 | 51,313.0 | 0.983 |

At 1% load 452 of 875 flows have an identical FCT to the last digit that opera-sim prints, so paths, circuits and packet timing agree.

Without `paths=1` margay sprays packets over all shortest paths of the current slice. At 10% load this lowers the mean FCT by 13% compared with opera-sim on a single path.

## A shuffle by RotorLB

For Figure 8 every host sends 100 kB to every host of the other 107 racks, all from time 0. The hosts hold these bulk flows until there is a direct circuit, as RotorLB does without its second hop (`bulk=1`). The authors publish the output of their simulator for it. The table shows the FCT in ms.

| | Shortest | 10th percentile | Median | Mean | 90th | 99th | Longest |
| --- | --- | --- | --- | --- | --- | --- | --- |
| opera-sim, published | 43.36 | 54.83 | 59.14 | 59.08 | 63.44 | 64.43 | 64.58 |
| margay | 43.39 | 54.64 | 58.90 | 58.90 | 63.17 | 64.14 | 64.27 |

The paper reports 60 ms for the 99th percentile in Opera, and 223 and 227 ms for an expander and a folded Clos of the same cost.

A pair of racks has a circuit once per cycle, in which a host sends 80 packets, 13 or 14 to each host at the other end. A flow of 70 packets therefore takes 6 cycles, or 5 if it often gets the larger share. margay finishes 0.3 ms earlier because it sends the packets of a slot without gaps, while opera-sim spreads them over the slot.

The published output comes from longer slots than the published topology file has. Its completion times give a cycle of 10.68 ms, as in the paper (10.7 ms), while the file has 6.53 ms. We change the first of the slice times in the file from 48.8 to 87.2 µs.

## Pull pacing

The published simulator gives every flow its own pull pacer, so 2 flows to one host are pulled at twice its line rate. A comment in its `ndp.cpp` says that they should share one. The patch makes them share, and the table shows the patched version. As published (`PACER_PER_FLOW=1`), the mean FCT at 10% load is 4% higher, and 7% above margay's.

## Differences

- At 10% load, flows above 100 kB complete 1.5% earlier in margay at the median and 3% on average. This is not traced. opera-sim interleaves headers and data (640 bytes of headers, then 1,500 of data), and margay prioritizes headers strictly.
- The FCTs published for Figure 9 use 5 paths per pair of racks and a topology file that is not in the repository. We do not compare with them.
- Not run: the folded Clos and the expander that the paper compares with, and short and bulk flows at the same time.

## How to run

```console
$ reproductions/opera-2020/opera-sim.sh 10 100 >opera.txt
$ cargo run --release --features mimalloc --example opera_2020 -- target/opera-sim/topologies/dynexp_N=108_k=12_1path.txt \
      target/opera-sim/Figure9_websearch/opera/traffic_gen/flows_10percLLload_1sec_648hosts.htsim \
      until=100 paths=1 >margay.txt
```

Both print one line per completed flow: source, destination, bytes, FCT and start in ms. For the shuffle, whose published output is `Figure8_shuffle/opera/sim/output_100kB_opera_1path_1hopOnly.txt` in `target/opera-sim`:

```console
$ sed '2s/48800000/87200000/' "target/opera-sim/topologies/dynexp_N=108_k=12_1path.txt" >slots.txt
$ cargo run --release --features mimalloc --example opera_2020 -- slots.txt       target/opera-sim/Figure8_shuffle/opera/traffic_gen/flows_100kB_648hosts.htsim bulk=1 >shuffle.txt
```
