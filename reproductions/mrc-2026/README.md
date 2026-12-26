# MRC

[MRC](https://arxiv.org/abs/2605.04333) (Araujo et al., 2026) connects each NIC to four or eight parallel fabrics, sprays every connection over all of them by source routing, and leaves a path as soon as it loses a packet. Its paper measures what failures leave of a transfer. margay loses the same share for every failed port and switch, and nothing for failures between switches. With three timers fitted, it also follows the paper's all-reduce under packet loss.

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
| 20 links between T0s and T1s fail in turn (Figure 9c) | minimal impact | never below 759 |
| A T1 switch fails (Figure 11) | no steady loss | never below 761 |
| One of two paths on a plane drops 20% (Figures 12 and 13) | replaced at once, line rate kept | replaced at once, 762 to 764 from 0.1 ms on |
| Seven hosts send to one, and an eighth to its neighbour (Figure 18c) | 55.7 for each of the seven, 389 for the eighth | 52 to 57, and 385 |

Each lost port costs 95.4 Gb/s, which is its payload rate less the ACKs. In the last row the paper's testbed has no source routing, so its packets are 40 bytes shorter: 4,096 of 4,214 bytes on the wire is 389 Gb/s of 400, and 4,096 of 4,254 is 385. The seven flows get 378 together, because the headers of trimmed packets take the rest.

## Loss

Figure 16 of the paper is a ring all-reduce over 64 hosts of four ports at 100 Gb/s, whose NICs drop packets at random. The table gives its throughput in Gb/s by message size, with the paper's curves read from the PDF.

| Message | No loss: paper | margay | 0.1%: paper | margay | 1%: paper | margay |
| --- | --- | --- | --- | --- | --- | --- |
| 4 MB | 43 | 34 | 12 | 12 | 6 | 5 |
| 16 MB | 104 | 106 | 31 | 28 | 17 | 12 |
| 64 MB | 183 | 228 | 81 | 78 | 45 | 39 |
| 256 MB | 272 | 325 | 131 | 192 | 75 | 113 |
| 1 GB | 378 | 365 | 220 | 307 | 106 | 154 |
| 4 GB | 381 | not run | 339 | not run | 146 | not run |

Three timers that the paper leaves open are fitted to these curves: an RTO of 144 µs, a reordering window of 7.2 µs, and a probe of each retired path every 0.58 ms. The table therefore shows that one set of timers explains both loss rates. It is no prediction.

What sets the level at 1% is the rule that only a path without a loss carries data. A retired path returns after three probes, and at 1% losses come about as fast as paths return. During the 1 GB run the median host has 195 to 230 of its 256 paths retired, and in 29 of 30 samples some host has none left. With probes four times as often the same run gives 253 Gb/s. At 0.1% the median is about 30 paths.

margay's ring starts a step when the one before it has ended. We think NCCL overlaps them, which would explain why the paper is ahead at 1 GB without loss.

## A SACK that says things once

The standard gives an example of how a receiver picks the 64 packets its next SACK covers (Section 3.5.12.4.3): from the lowest new arrival up, each once. margay had this rule first. In the experiment of Figure 12 the dropping path also drops ACKs, and what a lost ACK had said was not said again. The sender took arrived packets for lost and retired good paths, and throughput fell to between 415 and 560 Gb/s for half a millisecond. margay's receiver now goes round the packets it holds out of order, so a lost ACK costs one round, and the loss of throughput is gone.

## Differences

- The paper's NICs take seconds to move all connections off a failed port, and margay's sender takes an RTT. Only the steady state is compared.
- The delay of a NIC, 2.2 µs at each end, is part of the delay of its links.
- Not run: the comparison with RoCE, which needs DCQCN and PFC, and the all-to-all of Figure 17.

## To run it again

```console
$ cargo run --release --example mrc_2026 -- ports
$ cargo run --release --example mrc_2026 -- incast steps=1000
$ cargo run --release --example mrc_2026 -- ring megabytes=64 permille=10
```

The other experiments are `cables`, `t0`, `t1` and `path`.
