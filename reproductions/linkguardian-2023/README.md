# LinkGuardian

[LinkGuardian](https://doi.org/10.1145/3603269.3604853) (Joshi, Song, Khooi, Budhdev, Mishra, Chan and Leong, SIGCOMM 2023) sends corrupted packets again on the link that corrupted them, so that hosts do not notice. The switch before the link numbers packets and keeps copies. The switch behind it asks for what is missing, and holds later packets back to keep the order. We compare margay with the authors' measurements on 2 Tofino switches. The speed that is left of a link of 100 Gb/s is within 2%, and the goodput of CUBIC over a protected link within 0.1%. The same parts of LinkGuardian remove the same tails of the FCT.

## Setup

The reference is the paper and the [authors' repository](https://github.com/NUS-SNL/linkguardian) at commit `bd46f4b`, which has their P4 programs, settings and some results. margay is `examples/linkguardian_2023.rs` with the preset [`linkguardian-2023`](../../src/model/presets/linkguardian-2023.md): a host, 2 switches and a host in a row, where the link between the switches loses each packet with the same probability. Ranges are over 3 seeds.

A P4 program on a Tofino cannot hold a packet. It sends the packet round a port of 100 Gb/s that leads back into the switch, and looks after each round whether it is the packet's turn. We model this port, since it costs speed. Two times are not in the paper, and we take them from other measurements of the authors: a round takes 1.11 µs besides the packet itself, and the way from one switch to the other 0.74 µs.

## Speed of a protected link

Packets of 1,518 bytes come at 98.8 Gb/s, preamble and gap included. The table has the speed at which they leave the second switch, as Figure 8 of the paper. The loss rates are those that the authors measured. The third row is the example run in the README of their artifact.

| Loss rate | Copies | LinkGuardian, testbed | margay | LinkGuardianNB, testbed | margay |
| --- | --- | --- | --- | --- | --- |
| 1.43×10⁻⁵ | 1 | 98.76 Gb/s | 98.77 to 98.78 Gb/s | | 98.78 Gb/s |
| 9.16×10⁻⁵ | 1 | 98.74 Gb/s | 98.38 to 98.56 Gb/s | | 98.78 Gb/s |
| 1.00×10⁻³ | 2 | 92.25 Gb/s | 90.49 to 91.34 Gb/s | 98.74 Gb/s | 98.78 Gb/s |
| 1.16×10⁻³ | 2 | 90.88 Gb/s | 89.70 to 90.24 Gb/s | | 98.78 Gb/s |

LinkGuardianNB lets later packets pass, so a loss only costs it the copies. With order, packets wait behind the one that is missing. Those that arrive meanwhile queue between those that go round, and then the next in order is seldom the next to come back. The port has only 1% more capacity than the load needs, so every round in vain makes its queue longer, until the first switch is paused. At the highest rate a loss costs the link 8.6 µs on the testbed and 9.4 to 9.9 µs in margay, though the copy is there after 1.7 to 3 µs.

The time of a round matters. With 0.6 µs in place of 1.11 µs the last row has 93.5 to 93.6 Gb/s.

The reordering buffer has 83.6 kB at most on the testbed and 64 kB in margay. Copies take 22.8 kB with LinkGuardianNB and 41.8 kB with LinkGuardian on the testbed, and 24 kB in margay with both. We have not traced these differences.

## What is still lost

A packet is lost if all its copies are, so N copies turn a loss rate of p into p to the power of N + 1. The authors sent more than 10¹⁰ packets and measured 5.97×10⁻¹⁰, 7.56×10⁻⁹ and 1.29×10⁻⁹ for the first, second and last row of the table above, where the formula has 2.0×10⁻¹⁰, 8.4×10⁻⁹ and 1.6×10⁻⁹. margay follows it at loss rates that need fewer packets. With 1 packet in 100 corrupted and 1 copy, 93 to 100 of a million are lost, where the formula has 100. With 1 in 10 and 2 copies it is 999 to 1,011 of a million, and 1,000.

## Goodput

One CUBIC flow crosses links of 10 Gb/s, as in Table 3. The RTT at this speed is not in the paper. We use 125 µs, for which margay agrees at a loss rate of 10⁻³.

| Loss rate | No protection, testbed | margay | LinkGuardian, testbed | margay | LinkGuardianNB, testbed | margay |
| --- | --- | --- | --- | --- | --- | --- |
| 0 | 9.49 Gb/s | 9.49 Gb/s | 9.47 Gb/s | 9.47 Gb/s | 9.47 Gb/s | 9.47 Gb/s |
| 10⁻⁵ | 9.48 Gb/s | 9.49 Gb/s | 9.47 Gb/s | 9.47 Gb/s | 9.47 Gb/s | 9.47 Gb/s |
| 10⁻⁴ | 8.01 Gb/s | 8.96 to 9.13 Gb/s | 9.47 Gb/s | 9.47 Gb/s | 9.47 Gb/s | 9.47 Gb/s |
| 10⁻³ | 3.48 Gb/s | 3.39 to 3.51 Gb/s | 9.46 Gb/s | 9.46 Gb/s | 9.46 Gb/s | 9.46 Gb/s |
| 10⁻² | 1.46 Gb/s | 0.96 to 1.00 Gb/s | 9.20 Gb/s | 9.20 Gb/s | 9.20 Gb/s | 9.20 Gb/s |

With protection the goodput is what 3 bytes per packet and the copies leave. Without it a single RTT does not fit all loss rates: the testbed is slower at 10⁻⁴ and faster at 10⁻². It also varies more than margay. The artifact's README has 2.61 Gb/s at 10⁻³, and pings of 216 to 289 µs.

## Flow completion times

300,000 flows of 24,387 bytes run one after another over links of 100 Gb/s, and the link between the switches corrupts 1 packet in 1,000. This is Table 2, with the parts of LinkGuardian added one by one. The transport is DCTCP with an RTT of 30 µs and a minimum RTO of 1 ms.

| | 99.9%, testbed | margay | 99.99%, testbed | margay | 99.999%, testbed | margay |
| --- | --- | --- | --- | --- | --- | --- |
| No loss | 167 µs | 62 µs | 198 µs | 62 µs | 253 µs | 62 µs |
| Loss, no protection | 3,400 µs | 1,122 µs | 4,036 µs | 1,122 µs | 4,160 µs | 1,122 µs |
| Copies | 212 µs | 64 to 1,122 µs | 3,606 µs | 1,122 µs | 4,107 µs | 1,122 µs |
| Copies, order | 193 µs | 65 to 1,124 µs | 3,774 µs | 1,125 µs | 4,088 µs | 1,125 to 1,128 µs |
| Copies, dummies: LinkGuardianNB | 196 µs | 64 µs | 314 µs | 64 µs | 357 µs | 64 µs |
| All: LinkGuardian | 168 µs | 65 µs | 194 µs | 65 µs | 236 µs | 66 µs |

A flow that loses one of its last 3 segments waits for a timer. This happens to 0.3% of the flows. Copies leave the 0.1% that lose the last segment, since no later packet shows the gap. Only dummies help these. A share of 0.1% is also the step of the 99.9th percentile, so in margay that percentile is on either side of it, depending on the seed.

At the 99.9th percentile LinkGuardian makes the FCT 20x shorter on the testbed and 17x in margay. The hosts of the testbed add noise, and margay's do not: without loss the 99th percentile is 152 µs there. A flow that waits for a timer takes 3.4 to 4.2 ms on the testbed. Its kernel, a low-latency build of Linux 5.4, counts timers in whole ms, where margay's are exact.

With RoCEv2 and go-back-N, order counts. A packet that comes late makes the receiver ask for all from the gap on. The authors' README has 100,000 flows of the same size.

| | 99.9%, testbed | margay | 99.99%, testbed | margay |
| --- | --- | --- | --- | --- |
| Loss, no protection | 1,090 µs | 51 to 1,035 µs | 1,335 µs | 1,035 µs |
| LinkGuardianNB | 40 µs | 35 µs | 88 µs | 51 µs |
| LinkGuardian | 36 µs | 23 µs | 68 µs | 24 µs |

DCTCP flows of 2 MB are where margay and the testbed disagree. In the paper LinkGuardian makes the 99.9th percentile 4x shorter and LinkGuardianNB 2x. In margay it is 4.6x to 4.7x and 6.3x to 6.4x. A late packet makes the sender reduce its window. margay's sender sees from the timestamp in the next ACK that nothing was lost, and takes the reduction back. A goodput of 9.49 Gb/s leaves no room for timestamps in a segment, so a sender of the testbed learns it at least an RTT later.

## How to run

```console
$ cargo run --release --features mimalloc --example linkguardian_2023 -- speed
$ cargo run --release --features mimalloc --example linkguardian_2023 -- loss
$ cargo run --release --features mimalloc --example linkguardian_2023 -- goodput
$ cargo run --release --features mimalloc --example linkguardian_2023 -- flows
$ cargo run --release --features mimalloc --example linkguardian_2023 -- flows transport=roce
$ cargo run --release --features mimalloc --example linkguardian_2023 -- flows size=2000000 flows=10000
```

Each takes 15 to 40 s. `seed=2` repeats a run with other random numbers, and `speed round=600` has the shorter round.
