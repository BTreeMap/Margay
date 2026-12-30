# reTCP

[Mukerjee et al.](https://www.usenix.org/conference/nsdi20/presentation/mukerjee) (NSDI 2020) connect 2 racks with an 80 Gb/s circuit for 180 µs in every 4.8 ms, and with a 10 Gb/s packet network the rest of the time. A circuit lasts about 4 RTTs, which is too short for CUBIC to grow its window by 8x, so CUBIC uses half of the circuit. The paper has 2 remedies: the ToR enlarges its queue some time before the circuit (dynamic buffer resizing), and a sender doubles its window when the ToR signals the circuit in ACKs (reTCP). With both, circuit utilization on their testbed grows 1.91x and the 99th percentile latency 1.20x. In margay it is 1.84x and 1.16x.

## Setup

As in the paper, 16 hosts of a rack send to 16 of another without pause for 3,000 weeks of 4.8 ms. The ToR queue holds 16 packets of 9,000 bytes. With resizing it holds 50, from some time before the circuit until the circuit ends. For 20 µs before a circuit the network is dark. ACKs use the packet network during a circuit and a circuit otherwise, as on the testbed, so the base RTT is always 40 µs.

margay is `examples/retcp_2020.rs` with the preset [`retcp-2020`](../../src/model/presets/retcp-2020.md). The ToR and the sender of the paper are written in `examples/etalon` against the interfaces `Program` and `CongestionControl`. The ToR sets ECE in ACKs while its queue is enlarged.

## Results

The first table shows the circuit utilization of CUBIC with a static queue. The arithmetic assumes that the window does not grow during a circuit: the queue plus the 5.6 packets that the packet network has in flight, over the BDP of the circuit, 44.4 packets.

| Queue, packets | 4 | 8 | 16 | 32 | 64 | 128 |
| --- | --- | --- | --- | --- | --- | --- |
| Paper | 21% | 31% | 49% | 77% | 100% | 100% |
| margay | 20% | 30% | 47% | 80% | 100% | 100% |
| Arithmetic | 22% | 31% | 49% | 85% | 100% | 100% |

The 99th percentile latency between the ToRs is 139 µs with 16 packets and 485 µs with 64. The paper has 123 and 484 µs.

The second table shows CUBIC with a queue that is resized to 50 packets some time before the circuit.

| Time before the circuit, µs | 0 | 300 | 600 | 900 | 1,200 | 1,500 | 1,800 | 2,100 | 2,400 | 2,700 | 3,000 |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| Paper | 49% | 60% | 65% | 72% | 79% | 86% | 91% | 96% | 98% | 97% | 97% |
| margay | 47% | 64% | 72% | 80% | 89% | 96% | 99% | 100% | 99% | 98% | 98% |

margay's CUBIC fills the larger queue faster, which gives it up to 10 points more utilization. At 1,800 µs its 99th percentile latency is 326 µs, against 286 µs in the paper.

The third table shows reTCP with the same resizing.

| Time before the circuit, µs | 0 | 50 | 100 | 150 | 200 | 250 | 300 |
| --- | --- | --- | --- | --- | --- | --- | --- |
| Paper | 80% | 87% | 91% | 93% | 94% | 93% | 93% |
| margay | 72% | 83% | 85% | 86% | 88% | 89% | 91% |

At 150 µs the 99th percentile latency is 161 µs, against 147 µs in the paper.

The last table shows other algorithms with a queue that is resized 1,200 µs ahead.

| | Reno | CUBIC | DCTCP | Vegas | BBRv1 |
| --- | --- | --- | --- | --- | --- |
| Paper | 95% | 79% | 88% | 92% | 43% |
| margay | 99% | 89% | 80% | 73% | 41% |

BBR has the lowest utilization in both, because it sets its window from the bandwidth it has measured and ignores the larger queue.

## Differences

- reTCP without resizing gains little in the paper: 6 points with 32 packets, and 2.65% on average over all queue sizes. In margay it goes from 47% to 71% with 16 packets and from 80% to 96% with 32. The burst of a doubled window finds more room in margay's queue than on the testbed, and we do not know why. ACK aggregation at the receiving rack does not explain it: with one batch of ACKs every 20 µs reTCP still gains 21 points.
- Vegas and DCTCP utilize the circuit less in margay, by 19 and 8 points. We do not know why.
- The speed of the host links matters. The paper says 10 Gb/s. The authors' code sets 40 Gb/s, which we use. At 10 Gb/s hosts cannot send faster than the packet network, so packets queue at the hosts instead of the ToR. CUBIC with 16 packets then has 43%, and reTCP with resizing 150 µs ahead has 76%.
- The testbed slows the network down 20x while kernel timers keep real time, as far as the paper and the code show. We therefore use a minimum RTO of 10 ms for Linux's 200 ms. With 200 ms, CUBIC with 16 packets has 44% and reTCP with resizing 150 µs ahead 78%.

## How to run

```console
$ cargo run --release --features mimalloc --example retcp_2020 -- retcp 16 50 150
$ cargo run --release --features mimalloc --example retcp_2020 -- cubic 16 16 0
```
