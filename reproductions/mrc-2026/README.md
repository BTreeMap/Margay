# MRC

[MRC](https://arxiv.org/abs/2605.04333) (Araujo et al., 2026) connects each NIC to four or eight parallel fabrics, sprays every connection over all of them by source routing, and leaves a path as soon as it loses a packet. Its paper measures what failures leave of a transfer. margay loses the same share for every failed port and switch, and nothing for failures between switches. With three timers fitted, it also follows the paper's all-reduce under packet loss. RoCEv2 beside it suffers from collisions and pauses as it does on the paper's testbed.

## What was run

margay is `examples/mrc_2026.rs`, on the Ultra Ethernet transport with what MRC adds: entropy values that are paths, retired on a loss and probed before they return, and ACKs that say which ports of a host are down. The paper gives no table of parameters. The preset [mrc-2026](../../src/model/presets/mrc-2026.md) says where each number is from. The header is 138 bytes, and the delays are set so that the two latencies the paper measures hold.

Two hosts of eight ports at 100 Gb/s send to each other without end. What the paper does over seconds is done here over tenths of milliseconds, about seven RTTs each, because a sender reacts within a few RTTs.

## Failures

The table gives each experiment, what the paper reports, and margay's payload throughput in Gb/s. The paper's bandwidths of incast flows are read from the drawing commands of its PDF.

| Experiment | Paper | margay |
| --- | --- | --- |
| No failure (Section 5.2.1) | about 770 | 770.3 by the header, 763 with the ACKs of the other direction |
| Four of eight ports fail, one at a time (Figure 9a) | falls with each | 763, 668, 572, 477, 382 |
| Four ports fail at once (Figure 9b) | about half, and recovers | 382, then 763 |
| The T0 switch of one plane fails (Figure 10) | about 100 less | 95 less |
| 20 links between T0s and T1s fail in turn (Figure 9c) | minimal impact | never below 751 |
| A T1 switch fails (Figure 11) | no steady loss | never below 757 |
| One of two paths on a plane drops 20% (Figures 12 and 13) | replaced at once, line rate kept | replaced within 0.2 ms, 762 to 764 from then on |
| Seven hosts send to one, and an eighth to its neighbour (Figure 18c) | 55.7 for each of the seven, 389 for the eighth | 52 to 57, and 385 |

Each lost port costs 95.4 Gb/s, which is its payload rate less the ACKs. In the last row the paper's testbed has no source routing, so its packets are 40 bytes shorter: 4,096 of 4,214 bytes on the wire is 389 Gb/s of 400, and 4,096 of 4,254 is 385. The seven flows get 378 together, because the headers of trimmed packets take the rest.

## Loss

Figure 16 of the paper is a ring all-reduce over 64 hosts of four ports at 100 Gb/s, whose NICs drop incoming packets at random, data and ACKs alike. The table gives its throughput in Gb/s by message size, with the paper's curves read from the PDF.

| Message | No loss: paper | margay | 0.1%: paper | margay | 1%: paper | margay |
| --- | --- | --- | --- | --- | --- | --- |
| 4 MB | 43 | 34 | 12 | 15 | 6 | 6 |
| 16 MB | 104 | 106 | 31 | 33 | 17 | 13 |
| 64 MB | 183 | 228 | 81 | 71 | 45 | 40 |
| 256 MB | 272 | 325 | 131 | 156 | 75 | 73 |
| 1 GB | 378 | 365 | 220 | 278 | 106 | 100 |
| 4 GB | 381 | 377 | 339 | 350 | 146 | 158 |

Three timers that the paper leaves open are fitted to the curves with loss up to 1 GB: an RTO of 144 µs, a reordering window of 72 µs, and a probe of each retired path every 1.73 ms. So the table shows that one set of timers explains both loss rates, within 26%. It is a prediction for 4 GB alone, which was not part of the fit and is 1%, 3% and 8% off. The window matters little: with any from 22 to 144 µs the typical error up to 256 MB is 15% to 20%.

What sets the level at 1% is the rule that only a path without a loss carries data. A retired path returns after three probes, and at 1% losses come about as fast as paths return. During the 1 GB run the median host has 196 to 256 of its 256 paths retired, and in 33 of 35 samples some host has none left. With probes four times as often the same run gives 240 Gb/s. At 0.1% the median is about 40 paths.

margay's ring starts a step when the one before it has ended. We think NCCL overlaps them, which would explain why the paper is ahead at 1 GB without loss.

## Beside RoCEv2

The paper sets RoCEv2 with ECMP, PFC and DCQCN beside MRC on a testbed of 16 hosts in four racks under four spines, all at 400 Gb/s (Figures 18, 20 and 21). `examples/mrc_2026_roce.rs` runs it. The paper gives no parameters, so the buffer is a Tomahawk 5's, a port pauses when it holds an eighth of what is free, and DCQCN has the timers of its paper with thresholds and steps scaled to 400 Gb/s. ECMP maps the queue pairs (QPs) in ten ways. Throughput is payload in Gb/s, of which a link carries 389.

In the first experiment the hosts of two racks each send to a host of the other two, which fills the links between the switches.

| QPs, congestion control | The paper | margay |
| --- | --- | --- |
| 1, PFC alone or with DCQCN | line rate for some, a half or a third for others, and other numbers in each run | of 80 transfers 23 at line rate, 34 at a half, 15 at a third and 8 at a quarter, with either |
| 8, PFC alone | only marginally better, because a paused NIC slows all its QPs | 130 to 389, mean 309, against a mean of 228 with one QP |
| 8, DCQCN | avoids this | 331 to 389, mean 382 |
| MRC with 1 QP | 390 for all | 385 for all |

In the second, seven hosts send to one, and an eighth sends to a neighbour of that one, where nothing is full.

| QPs, congestion control | The eighth host, the paper | margay |
| --- | --- | --- |
| 1, PFC alone | 30 to 100 | 26 to 129, median 43 |
| 8, PFC alone | not in the text | 39 to 350, median 75 |
| 1, DCQCN | about 25% below line rate | 188 to 339, mean 272, which is 30% below |
| 8, DCQCN | a smaller loss on average, with seconds at 100 | 389, no loss after the first 40 ms, and 26 to 61 between 5 and 10 ms |
| MRC with 1 QP | no loss | 385, no loss |

The one row that differs is the last with DCQCN. In margay the 56 QPs of the incast settle at their share, and then no port pauses. On the testbed DCQCN never keeps the queue short enough to do without pauses, and the authors call its tuning very hard.

## A SACK that says things once

The standard gives an example of how a receiver picks the 64 packets its next SACK covers (Section 3.5.12.4.3): from the lowest new arrival up, each once. margay had this rule first. In the experiment of Figure 12 the dropping path also drops ACKs, and what a lost ACK had said was not said again. The sender took arrived packets for lost and retired good paths, and throughput fell to between 415 and 560 Gb/s for half a millisecond. margay's receiver now goes round the packets it holds out of order, so a lost ACK costs one round, and the loss of throughput is gone.

## Differences

- The paper's NICs take seconds to move all connections off a failed port, and margay's sender takes an RTT. Only the steady state is compared.
- The delay of a NIC, 2.2 µs at each end, is part of the delay of its links.
- Not run: the ring and the all-to-all over RoCEv2 (Figures 16 and 17).

## To run it again

```console
$ cargo run --release --features mimalloc --example mrc_2026 -- ports
$ cargo run --release --features mimalloc --example mrc_2026 -- incast steps=1000
$ cargo run --release --features mimalloc --example mrc_2026 -- ring megabytes=64 permille=10
$ cargo run --release --features mimalloc --example mrc_2026_roce -- 10 40
```

The other experiments of the first are `cables`, `t0`, `t1`, `path` and `balance`. The last command takes seven minutes, and one with 5 in place of 40 half a minute.
