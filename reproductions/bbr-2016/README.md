# BBR

[BBR](https://doi.org/10.1145/3012426.3022184) (Cardwell et al., ACM Queue 2016) models its path by the maximum delivery rate and the minimum RTT, paces at the former and keeps about 2 BDPs in flight. This page is about version 1. [BBR version 3](../draft-ietf-ccwg-bbr-07/README.md) has its own. margay's BBR fills a 10 Mb/s link with a mean queue of 4 packets, where the paper reports essentially none, and its goodput with up to 10% random loss is within 3% of what its gains predict. ns-3.49 keeps a queue of 27 packets in the same scenario because of a bug in its rate samples. With the bug fixed it has 3.

## Setup

Each flow has a host of its own at each end, connected at 1 Gb/s to a bottleneck link with a drop-tail queue. Segments carry 1,448 bytes and every segment is acknowledged. margay is `examples/bbr_2016.rs` with the preset [`bbr-2016`](../../src/model/presets/bbr-2016.md), over a sender with SACK and RACK-TLP. The algorithm is written from the paper and from `tcp_bbr.c` of Linux, and the CUBIC beside it is that of the preset `linux-6.18`. ns-3 is [ns-3.cc](ns-3.cc), the same scenario with `TcpBbr` of ns-3.49.

## One flow

The bottleneck has 10 Mb/s, an RTT of 40 ms and a queue of 100 packets, as in the paper's Figure 5 and ns-3's example. The BDP is 34.5 segments. A run takes 60 s.

| | margay | ns-3.49 | ns-3.49, fixed |
| --- | --- | --- | --- |
| Goodput, Mb/s | 9.460 | 9.447 | 9.446 |
| Max queue in Startup, packets | 69 | 68 | 65 |
| Mean queue after 1 s | 4.1 | 27.3 | 3.1 |
| Max queue after 1 s | 13 | 41 | 12 |
| First ProbeRTT, and its length | 10.16 s, 0.25 s | 10.05 s, 0.28 s | 10.05 s, 0.24 s |

Startup builds a queue of 2 BDPs, the bound that the paper gives. Drain empties it, and then each cycle of 8 phases adds 0.25 BDP and removes it again.

A rate sample is the bytes delivered while a segment was in flight, over the time that took. In ns-3 2 segments that leave between 2 ACKs have the same count of delivered bytes, and for the second `TcpRateLinux::SkbDelivered` keeps the time of the first, because it compares the counts with `>`. The sample is then 3% too high. BBR paces only 1% below its estimate, so the queue grows until cwnd limits it. [rate-sample.patch](rate-sample.patch) changes the comparison to `>=`.

## Goodput under random loss

The bottleneck has 100 Mb/s and an RTT of 100 ms and drops packets at random, as in the paper's Figure 8. The table shows the goodput in Mb/s over 60 s, as ranges over 3 seeds.

| Loss rate | Upper bound | BBR | CUBIC |
| --- | --- | --- | --- |
| 0.001% | 96.5 | 94.8 | 95.5 |
| 0.01% | 96.5 | 94.8 | 21.5 to 34.2 |
| 0.1% | 96.4 | 94.4 to 94.5 | 5.2 to 6.9 |
| 1% | 95.6 | 92.0 to 92.5 | 1.3 to 1.7 |
| 2% | 94.6 | 89.8 to 90.1 | 1.0 |
| 5% | 91.7 | 84.0 to 84.3 | 0.5 to 0.6 |
| 10% | 86.9 | 73.4 to 74.0 | 0.3 to 0.4 |
| 15% | 82.1 | 7.0 to 64.8 | 0.2 to 0.3 |
| 20% | 77.2 | 1.2 to 17.9 | 0.2 |
| 30% | 67.6 | 0.3 to 0.6 | 0.1 |

As in the paper, CUBIC loses 90% of its goodput at 0.1% loss. The paper's BBR stays at the upper bound up to 5% loss and close to it up to 15%. margay's BBR is 8% below the bound at 5% loss and 15% at 10%, which follows from its gains. Probing at 1.25 fills the link, so the estimate is the link rate times 1 - p. The 6 phases with a gain of 1 pace at 99% of that and lose p again. Together with ProbeRTT this gives 90.9, 83.7 and 75.2 Mb/s at 1%, 5% and 10% loss, within 3% of margay. Above a loss rate of 19%, 1 - 1/(1.25 × 0.99), even the probing phase delivers less than the estimate, and the estimate collapses.

ns-3 has 87.5 Mb/s at 1% loss. It has no RACK, so a segment that is lost twice waits for the RTO.

## Several flows

The table shows the last 20 of 60 s for flows that start 1 s apart on a link with 100 Mb/s and an RTT of 10 ms.

| Flows | Median queue, BDPs | Jain's index |
| --- | --- | --- |
| 1 | 0.02 | 1 |
| 2 | 1.01 | 1.000 |
| 5 | 1.20 | 1.000 |
| 10 | 1.44 | 0.999 |

As in the paper's Figure 6, the flows synchronize their ProbeRTT and converge to equal shares after a few cycles. The queue comes from the max filter: each flow takes the best of 10 rounds, the estimates add up to more than the link rate, and cwnd limits the flows at 2 BDPs.

## Beside CUBIC

The table shows the share of a 10 Mb/s link with an RTT of 40 ms that a BBR flow gets beside a CUBIC flow, between 60 and 260 s. The model is that of [Ware et al.](https://par.nsf.gov/servlets/purl/10121285) (IMC 2019), who report a median error of 5% against Linux.

| Buffer, BDPs | margay | ns-3.49 | ns-3.49, fixed | Model |
| --- | --- | --- | --- | --- |
| 2 | 0.45 to 0.47 | 0.62 | 0.51 | 0.78 |
| 8 | 0.42 to 0.47 | 0.26 | 0.39 | 0.55 |
| 64 | 0.03 to 0.05 | 0.08 | 0.15 | 0.37 |

BBR gets less than in the model in both simulators. The model takes the minimum RTT to include the queue that CUBIC keeps during ProbeRTT. In the simulators CUBIC backs off within the 10 s that BBR remembers, so the minimum RTT and with it BBR's window are smaller. We did not reproduce the testbed.

## Differences

- Not run: the paper's Figure 3, where the link rate changes during a flow. margay's link rates are constant.
- Not implemented: the policer estimate and the allowance for aggregated ACKs, which Linux and ns-3 have.

## How to run

```console
$ cargo run --release --features mimalloc --example bbr_2016 -- mbps=10 rtt=40 queue=100 every=10
$ cargo run --release --features mimalloc --example bbr_2016 -- loss=1000 queue=5000
$ cargo run --release --features mimalloc --example bbr_2016 -- rtt=10 queue=1000 flows=5 apart=1000 from=40 every=10
$ cargo run --release --features mimalloc --example bbr_2016 -- mbps=10 rtt=40 queue=267 others=1 seconds=260 from=60
$ reproductions/ns-3.sh reproductions/bbr-2016/ns-3.cc --mbps=10 --rtt=40 --queue=100 --every=10
$ export NS3_PATCH=reproductions/bbr-2016/rate-sample.patch
```

With the last line set, the script builds and runs a second ns-3 with the fix.
