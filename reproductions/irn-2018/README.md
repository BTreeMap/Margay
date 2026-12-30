# IRN

[IRN](https://doi.org/10.1145/3230543.3230557) (Mittal et al., SIGCOMM 2018) changes RoCEv2 in 2 ways so that it does not need PFC. The receiver keeps packets that arrive out of order and the sender retransmits only what is lost, instead of go-back-N. And a flow has at most 1 BDP of packets in flight (BDP-FC). We run IRN without PFC, and go-back-N with PFC, in margay and in an ns-3 that has both. On the same flows the mean FCT under IRN is 1% to 6% higher in margay, and that of go-back-N with PFC is within 3%. In the paper's own scenario margay's mean slowdown is within 30% of the paper's at 30% to 90% load, and IRN beats RoCEv2 with PFC at each.

## Comparison with ns-3

The paper's simulator is not public. The ns-3 of the ConWeave authors, [conweave-ns3](https://github.com/conweave-project/conweave-ns3) at commit `236a801`, has an IRN mode. [ns-3.sh](ns-3.sh) runs it with [conweave-ns3.patch](conweave-ns3.patch). margay is `examples/irn_2018.rs` with the preset [`conweave-ns3-236a801`](../../src/model/presets/conweave-ns3-236a801.md).

Both simulate the authors' leaf-spine fabric: 128 hosts at 100 Gb/s, 8 leaves, 8 spines, 2:1 oversubscribed, 1 µs per link. Web search flows arrive as a Poisson process for 2 ms at 40% of each host's link, about 730 of them. Each flow takes the same path in both. There is no congestion control, so a flow sends at line rate, as in the paper's base case. IRN runs with 1 MiB of buffer per switch so that packets are lost, and RoCEv2 with the default of 9 MiB. Slowdown is the FCT over the FCT alone in the network. Ranges are over 3 sets of flows of 1.0 to 1.3 million packets. margay's entries are means over 10 seeds for each set. Seeds decide which of 2 packets that meet goes first, and so which are lost. Under IRN a few timeouts depend on that, and the mean FCT of a single run is from 2% below that of ns-3 to 14% above it.

| Metric | IRN, ns-3 | margay | RoCEv2 with PFC, ns-3 | margay |
| --- | --- | --- | --- | --- |
| Mean FCT, µs | 309 to 345 | 313 to 360 | 366 to 395 | 368 to 390 |
| Mean slowdown | 1.93 to 2.13 | 2.05 to 2.23 | 3.71 to 3.84 | 3.74 to 3.84 |
| Median slowdown | 1.55 to 1.60 | 1.58 to 1.60 | 2.04 to 2.16 | 2.10 to 2.23 |
| 99th percentile slowdown | 6.6 to 8.3 | 8.8 to 10.8 | 21.1 to 22.2 | 19.4 to 20.4 |
| Retransmissions | 4,040 to 5,896 | 5,622 to 7,250 | 0 to 11,762 | 0 |
| Timeouts | 42 to 58 | 57 to 94 | 0 | 0 |

Between 65% and 74% of the flows have an FCT within 5% of that in ns-3. margay loses more packets because it gives a spine the buffer of a leaf, 847 kB after what is set aside, where a spine in ns-3 has 981 kB.

The patch changes 2 rules of the simulator:

- As published, a NACK makes the sender retransmit every packet that is not acknowledged, also those still in flight. The paper retransmits the first such packet, and others only once a later one has arrived. `AS_PUBLISHED=1` runs the published sender. It loses 2.2x to 3.2x as many packets and retransmits 26,052 to 27,082.
- As published, a queue of a lossless class drops packets at its dynamic threshold. In one of the 3 sets 466,080 packets were lost that way. With the patch only the shared buffer limits it.

## The paper's scenario

Section 4.1 of the paper gives a fat tree of 54 hosts with 40 Gb/s links, 2 µs per link, 240 kB of buffer per input port, an RTO of 320 µs, or 100 µs with up to 3 packets in flight, and flows of which half are up to 1 kB and 15% are 200 kB to 3 MB. The preset is [`irn-2018`](../../src/model/presets/irn-2018.md). The paper does not say how sizes are spread within these classes, nor how long a run is. We spread them evenly and run for 100 ms, which is 29,000 to 88,000 flows. Ranges are over 3 seeds, and the paper's numbers are from its Table 3.

| Load | Mean slowdown, paper | margay | Mean FCT, paper | margay | 99th percentile FCT, paper | margay |
| --- | --- | --- | --- | --- | --- | --- |
| 30% | 1.85 | 1.69 to 1.72 | 0.2 ms | 0.18 to 0.19 ms | 2.4 ms | 1.9 ms |
| 50% | 3.38 | 2.83 to 2.96 | 0.3 ms | 0.31 to 0.33 ms | 4.6 ms | 3.4 to 3.6 ms |
| 70% | 8.24 | 5.93 to 6.45 | 0.9 ms | 0.69 to 0.78 ms | 15.3 ms | 8.3 to 9.9 ms |
| 90% | 14.03 | 15.56 to 16.63 | 1.9 ms | 2.37 to 2.57 ms | 33.4 ms | 31.4 to 34.6 ms |

The paper's main result is that IRN without PFC beats RoCEv2 with PFC. At 70% load it is 2.8x to 3.7x better in the 3 metrics, and in margay 2.8x to 3.9x. Over all loads the mean slowdown of RoCEv2 is 1.9x to 3.4x that of IRN.

- The paper's switches buffer at the input and serve inputs in turn. margay's have one buffer that all queues share, and serve a queue in order of arrival.
- The FCT of RoCEv2 with PFC at 70% load grows with the length of the run: pauses spread, and the fabric carries less than is offered. After 20 ms its mean slowdown is 11, after 200 ms 23. That of IRN goes from 4.5 to 6.4.
- The paper loses 8.5% of the packets at 70% load, and margay 3.4% to 4.0%.

## How to run

```console
$ cargo run --release --features mimalloc --example irn_2018 -- flows seed=1 >flows.txt
$ reproductions/irn-2018/ns-3.sh flows.txt irn
$ cargo run --release --features mimalloc --example irn_2018 -- leaf-spine irn flows.txt
$ cargo run --release --features mimalloc --example irn_2018 -- fat-tree irn load=70
```

For RoCEv2 with PFC write `roce` in place of `irn`. The script and `leaf-spine` print a line for each flow: source, destination, size, start, FCT and FCT alone, in ns. The first run of the script fetches the simulator and compiles it in `target/`.
