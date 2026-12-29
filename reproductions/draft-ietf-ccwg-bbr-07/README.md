# BBR version 3

BBR version 3 ([draft-ietf-ccwg-bbr-07](https://datatracker.ietf.org/doc/draft-ietf-ccwg-bbr/07/)) adds loss to the model of [version 1](../bbr-2016/README.md): if a bandwidth probe loses more than 2% of its packets, the sender bounds its data in flight. We compare margay's version with 2 studies of the authors' Linux kernel on testbeds. The queueing delay matches the numbers that Bless et al. give in their text for 1 and 2 flows, and is 7% to 11% lower for 32 flows. Beside CUBIC, Jain's index is within 0.04 of Zeynali et al. for buffers of up to 4 BDPs and within 0.12 for 8 and 16.

## Setup

As in both studies the bottleneck has 100 Mb/s and a drop-tail queue. Packets are 1,500 bytes, and buffers are in BDPs. margay is `examples/bbr_2016.rs` with `cc=bbr3` and the preset [`draft-ietf-ccwg-bbr-07`](../../src/model/presets/draft-ietf-ccwg-bbr-07.md), written from the draft. The CUBIC beside it is that of the preset [`linux-6.18`](../../src/model/presets/linux-6.18.md). Ranges are over 3 seeds, which decide when a flow probes.

## Queueing delay

[Bless et al.](https://dl.ifip.org/db/conf/networking/networking2025/1571125683.pdf) (IFIP Networking 2025) run flows for 60 s, 30 times each, and report the queueing delay in multiples of the base RTT. We sample it every ms after the first 10 s.

| Flows, base RTT, buffer | Paper | margay |
| --- | --- | --- |
| 1 of version 1, 50 ms, 8 BDPs | peaks of 0.25 to 0.3 | peaks of 0.26 |
| 1 of version 3, 50 ms, 8 BDPs | peaks near 1.25³ - 1 = 0.95 | peaks of 0.90 |
| 2, 50 ms, 0.8 BDP | median above 0.4, up to 0.6% loss | median 0.40 to 0.52, 0.26% to 0.30% loss |
| 2, 50 ms, 1 BDP | median above 0.5, up to 0.6% loss | median 0.48 to 0.56, 0.28% to 0.37% loss |
| 2, 50 ms, 2 and 8 BDPs | median above 1.0, at times above 1.5 | median 1.13 to 1.18, 99th percentile 1.50 to 1.54 |
| 32, 10 ms, 8 BDPs, no offloading | median 3.67 | median 3.26 to 3.42 |

A probe lasts until the bandwidth has not grown for 3 RTTs, each of which multiplies the data in flight by 1.25. With pacing 1% below the estimate, as in the draft, that is (1.25 × 0.99)³ - 1 = 0.90.

## Fairness

[Zeynali et al.](https://balakrishnanc.github.io/papers/zeynali-pam2024.pdf) (PAM 2024) run 2 flows with an RTT of 100 ms for 300 s and report Jain's index, which is 1 for equal shares and 0.5 if one flow has everything.

| Buffer, BDPs | Beside CUBIC, paper | margay | Second BBRv3 flow after 15 s, paper | margay |
| --- | --- | --- | --- | --- |
| 0.25 | 0.620 | 0.594 to 0.601 | 0.978 | 0.998 to 0.999 |
| 0.5 | 0.625 | 0.588 to 0.592 | 0.971 | 0.990 to 0.999 |
| 1 | 0.618 | 0.582 to 0.591 | 0.974 | 0.974 to 0.991 |
| 2 | 0.945 | 0.934 to 0.944 | 0.975 | 0.993 to 0.999 |
| 4 | 0.923 | 0.947 to 0.958 | 0.963 | 0.993 to 0.999 |
| 8 | 0.882 | 0.989 to 0.999 | 0.981 | 0.993 to 0.999 |
| 16 | 0.829 | 0.941 to 0.944 | 0.922 | 0.993 to 0.999 |

With buffers up to 1 BDP BBR gets 86 to 88 Mb/s and CUBIC 7 to 9. At 2 BDPs BBR gets 1.6x to 1.7x the goodput of CUBIC, and at 16 BDPs CUBIC gets 1.7x that of BBR. When 2 BBR flows start together they have an index of 0.982 to 1.000, and 0.984 to 0.999 in the paper.

At 2 BDPs the result depends on CUBIC's timer. The queue takes the RTT above 200 ms, and Linux's RTO is always at least 200 ms longer than the smoothed RTT. With the RTO of RFC 6298 and a minimum of 200 ms the timer expires in fast recovery, before the ACK of a retransmission can arrive. The index is then 0.989 to 0.998.

A late flow converges faster in margay. With 16 BDPs the paper reports more than 4 minutes. In margay the second flow reaches 80% of the first one's goodput after 33 to 47 s, in means over 5 s. The queue of 2 flows never exceeds 1.8 BDPs, so all buffers from 2 BDPs on give the same run. The paper measured a kernel from 2023, and the draft has changed since.

## Random loss

Goodput in Mb/s of 1 flow for 60 s at 100 Mb/s and 100 ms, with random loss on the link.

| Loss rate | Version 1 | Version 3 | CUBIC |
| --- | --- | --- | --- |
| 0.01% | 94.8 | 91.3 to 92.1 | 21.5 to 34.2 |
| 0.1% | 94.4 to 94.5 | 88.0 to 88.2 | 5.2 to 6.9 |
| 1% | 92.0 to 92.5 | 83.7 to 84.5 | 1.3 to 1.7 |
| 2% | 89.8 to 90.1 | 7.7 to 42.4 | 1.0 |
| 5% | 84.0 to 84.5 | 1.8 to 3.5 | 0.5 to 0.6 |

The draft wants version 3 to tolerate 1% loss and treats 2% as the sign that a probe went too high. This is where its goodput collapses.

## Not implemented

- The allowance for segmentation offloads. Segments leave one by one.
- Undoing the reaction to a spurious loss, and restarting from idle.
- ECN, which the draft leaves for later.

## How to run

```console
$ cargo run --release --features mimalloc --example bbr_2016 -- cc=bbr3 rtt=50 queue=333 flows=2 from=10 every=1
$ cargo run --release --features mimalloc --example bbr_2016 -- cc=bbr3 queue=833 others=1 seconds=300
$ cargo run --release --features mimalloc --example bbr_2016 -- cc=bbr3 queue=833 flows=2 apart=15000 seconds=300 from=15
$ cargo run --release --features mimalloc --example bbr_2016 -- cc=bbr3 loss=10000 queue=5000
```
