# FlowBender

With [FlowBender](https://doi.org/10.1145/2674005.2674985) (Kabbani, Vamanan, Hasan and Duchene, CoNEXT 2014) the sender balances the load. When more than 5% of the ACKs of an RTT carry an ECN mark, it changes a header field that switches hash for ECMP, and the flow takes another path. PLB (SIGCOMM 2022), which Linux has, follows the same rule with other numbers. On the same flows the mean FCT of an ns-3 that has FlowBender is in margay's range over 10 seeds in 3 of 4 cases, and 2.8% above it in the other. In the paper's own test, long flows between 2 racks, margay's mean FCT is within 11% of the paper's. ECMP is much slower in the paper than random hashing over the 8 routes.

## Comparison with ns-3

The setup is that of [CONGA](../conga-2014/README.md): 32 hosts, 4 leaves, 4 spines, 10 Gb/s, DCTCP and web search flows for 0.3 s. In the asymmetric case one leaf-spine link has 20% of the speed. The reference is [ns3-load-balance](https://github.com/snowzjx/ns3-load-balance) at commit `41a13506`, with `FlowBender` as the scheme. FCT is in ms. ns-3 has 1 run, and margay the range over 10 seeds.

| Links | Load | Scheme | Mean, ns-3 | margay | Mean up to 100 kB, ns-3 | margay | 99th percentile, ns-3 | margay |
| --- | --- | --- | --- | --- | --- | --- | --- | --- |
| Symmetric | 40% | ECMP | 4.29 | 4.18 to 4.59 | 0.48 | 0.45 to 0.49 | 50.6 | 45.0 to 58.4 |
| | | FlowBender | 4.36 | 4.29 to 4.48 | 0.40 | 0.39 to 0.41 | 51.6 | 52.2 to 58.8 |
| | 70% | ECMP | 9.18 | 8.40 to 10.16 | 0.73 | 0.72 to 0.77 | 97.7 | 90.6 to 123.6 |
| | | FlowBender | 11.15 | 10.49 to 10.76 | 0.60 | 0.60 to 0.63 | 138.9 | 125.4 to 139.3 |
| Asymmetric | 40% | ECMP | 10.33 | 8.92 to 17.53 | 0.94 | 0.84 to 1.03 | 233.9 | 211.7 to 461.9 |
| | | FlowBender | 5.29 | 5.12 to 5.61 | 0.61 | 0.58 to 0.66 | 58.2 | 53.3 to 64.4 |
| | 70% | ECMP | 11.14 | 11.42 to 13.58 | 1.39 | 1.39 to 1.61 | 190.5 | 215.2 to 330.3 |
| | | FlowBender | 9.69 | 8.54 to 9.86 | 1.33 | 1.23 to 1.63 | 143.4 | 122.5 to 143.7 |

Both simulators show the same gains and costs:

- FlowBender moves flows away from the slow link. At 40% load the mean is 49% below that of ECMP in ns-3 and 59% in margay.
- On symmetric links at 70% load flows up to 100 kB take 17% less time in ns-3 and 18% less in margay, but the mean is 21% higher in ns-3 and 19% in margay. Long flows pay for it: 1 RTT in 4 counts as congested, so they keep moving.

A segment on a shorter path also overtakes those sent before it, and NewReno takes that for loss. This is the smaller part of the cost: with RACK, which finds losses by time, the mean at 70% load is 3% lower.

## Long flows between two racks

In Section 4.2.2 of the paper 8, 16 or 24 flows of 250 MB go from one ToR to another in a different pod, over 8 routes of 10 Gb/s. `examples/flowbender_2014.rs` runs this with the preset [`flowbender-2014`](../../src/model/presets/flowbender-2014.md). FCT is in ms. margay has the mean over 10 seeds, and the paper one run or a mean, which it does not say.

| Flows | Scheme | Mean FCT, paper | margay | Longest FCT, paper | margay |
| --- | --- | --- | --- | --- | --- |
| 8 | FlowBender | 294 | 312 | 367 | 325 |
| | ECMP | 588 | 375 | 1,950 | 535 |
| 16 | FlowBender | 580 | 573 | 740 | 596 |
| | ECMP | 1,468 | 543 | 5,220 | 843 |
| 24 | FlowBender | 897 | 803 | 1,144 | 838 |
| | ECMP | 2,515 | 741 | 9,238 | 1,192 |

FlowBender's mean is within 6%, 1% and 11% of the paper's. The longest flow takes at most 1.04x the mean in margay and 1.3x in the paper.

ECMP does not agree. If each flow had 1 of the 8 routes at random, 8 flows could take at most 1,650 ms, with all of them on one route, and the paper has 1,950. So its ECMP spreads flows worse than a random hash, and the paper does not say how it hashes. Against random hashing, FlowBender lowers the longest FCT by 29% to 39%, where the paper finds 5x to 8x. It lowers the mean by 17% with 8 flows and raises it by 6% and 8% with 16 and 24.

The paper does not say how its TCP finds losses either. The table has RACK. With NewReno (`recovery=newreno`) the means are 320, 609 and 853 ms.

## PLB

PLB (Qureshi et al., SIGCOMM 2022) is `presets::linux_6_18::PLB`: a flow moves after 12 RTTs in a row with half of its packets marked, or after 3 if it has nothing in flight, and not within a minute after an RTO. A test checks these rules (`src/model/tcp/repath.rs`). We have not reproduced a result of its paper, which reports on Google's production network.

## How to run

```console
$ reproductions/conga-2014/ns-3.sh FlowBender 0.4 >flows.txt
$ cargo run --release --features mimalloc --example conga_2014 -- flows.txt lb=flowbender until=800 seed=1
$ cargo run --release --features mimalloc --example flowbender_2014 -- flows=8
$ cargo run --release --features mimalloc --example flowbender_2014 -- flows=8 lb=ecmp
```
