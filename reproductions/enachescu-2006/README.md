# Routers with very small buffers

[Enachescu, Ganjali, Goel, McKeown and Roughgarden](https://doi.org/10.1109/INFOCOM.2006.240) (INFOCOM 2006) argue that backbone routers need buffers of only 10 to 20 packets if TCP traffic is not too bursty, either because senders pace their packets or because access links are slow. They support this with a theorem and ns-2 simulations. We run the scenarios of Figures 1, 3, 4 and 5(b) in margay. The claims of all 4 hold, and the throughput of margay and ns-2.35 differs by at most 0.02 for every buffer from 2 to 200 packets.

## Setup

Long-lived flows with 1,000-byte packets and a maximum window of 32 packets share a link with a drop-tail buffer. The paper gives a mean RTT of 100 ms with random jitter. We spread RTTs evenly from 80 to 120 ms, the same in both simulators. The sender is NewReno. Paced TCP is the same sender with its window spread over an RTT. Throughput is measured from 100 to 300 s, where the paper measures from 200 to 1,000 s.

margay is `examples/enachescu_2006.rs` with the preset [`enachescu-2006`](../../src/model/presets/enachescu-2006.md). ns-2 is [ns-2.tcl](ns-2.tcl) on ns-2.35.

## Buffer size

As in Figure 1, 40 flows share 100 Mb/s. The table shows link utilization over 3 seeds.

| Buffer, packets | NewReno, ns-2.35 | NewReno, margay | Paced, margay |
| --- | --- | --- | --- |
| 1 | 0.05 | 0.11 | 0.21 |
| 2 | 0.14 to 0.15 | 0.14 to 0.15 | 0.37 |
| 5 | 0.25 | 0.24 to 0.25 | 0.67 |
| 10 | 0.34 to 0.35 | 0.34 | 0.92 to 0.93 |
| 20 | 0.45 to 0.46 | 0.45 | 0.96 to 0.97 |
| 50 | 0.62 to 0.63 | 0.62 | 1.00 |
| 70 | 0.69 to 0.70 | 0.69 to 0.70 | 1.00 |
| 90 | 0.76 to 0.77 | 0.75 to 0.76 | 1.00 |
| 100 | 0.79 | 0.78 to 0.79 | 1.00 |
| 120 | 1.00 | 1.00 | 1.00 |

In the paper Reno needs about 100 packets for 80% utilization and paced TCP needs 10. We see the same. At 120 packets nothing is dropped and all 40 flows stay at their maximum window.

With a buffer of 1 packet the result depends on the order of 2 events at one moment. With ACK clocking a packet often arrives just as the transmission of another ends. ns-2 handles the arrival first and drops the packet, because the buffer is still full. margay ends the transmission first.

## Many flows, and slow access links

The load is 80%, the buffer is 10 packets, and the link speed grows with the number of flows, as in Figure 3.

| Flows | NewReno, ns-2.35 | NewReno, margay | Paced, margay | 5 Mb/s access links, ns-2.35 | margay |
| --- | --- | --- | --- | --- | --- |
| 10 | 0.30 | 0.30 | 0.80 | 0.63 | 0.62 |
| 40 | 0.30 | 0.29 | 0.80 | 0.76 | 0.75 |
| 100 | 0.30 | 0.29 | 0.76 | 0.76 | 0.76 |
| 200 | 0.30 | 0.30 | 0.74 | 0.75 | 0.74 |
| 400 | 0.32 | 0.31 | 0.73 | 0.74 | 0.74 |

In the paper paced TCP stays at about 0.7 and Reno at about 0.2 regardless of the number of flows, and slow access links help Reno as much as pacing does. margay agrees, with Reno at 0.3.

## Load above capacity

Paced flows share 100 Mb/s, as in Figure 4, where 40 flows are 100% load.

| Buffer, packets | 20 flows | 40 | 100 | 200 |
| --- | --- | --- | --- | --- |
| 1 | 0.16 | 0.21 | 0.29 | 0.35 |
| 5 | 0.50 | 0.67 | 0.76 | 0.82 |
| 10 | 0.52 | 0.92 | 0.93 | 0.95 |
| 20 | 0.52 | 0.96 | 0.89 | 0.94 |
| 50 | 0.52 | 1.00 | 0.88 | 0.93 |
| 100 | 0.52 | 1.00 | 0.90 | 0.93 |
| 1,000 | 0.52 | 1.00 | 0.99 | 1.00 |

The paper has about 0.5 with 20 flows and 0.8 to 0.9 with 40. With 100 and 200 flows its throughput dips for buffers of 15 to 100 packets, because the flows partly synchronize, but stays above 0.8. margay shows the same dip: with 100 flows from 0.93 at 10 packets to 0.88 at 50.

## Speed of access links

Reno flows with windows of up to 10,000 packets share 1 Gb/s with a buffer of 10 packets, as in Figure 5(b).

| Access links, Mb/s | 1 | 2 | 4 | 6 | 8 | 10 | 12 | 14 | 16 | 18 |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| 100 flows | 0.10 | 0.20 | 0.40 | 0.60 | 0.80 | 0.95 | 0.85 | 0.78 | 0.79 | 0.77 |
| 200 flows | 0.20 | 0.40 | 0.80 | 0.82 | 0.80 | 0.81 | 0.80 | 0.80 | 0.79 | 0.78 |

As in the paper, throughput grows with the speed of the access links until the shared link is full, and then drops slowly, because faster access links space packets less. At 10 Mb/s the access links of 100 flows are together as fast as the shared link, and the throughput depends on the seed: 0.93 to 1.00 in margay and 0.96 to 1.00 in ns-2.35 over 3 seeds.

## Differences

- The paper's results are plots, so the numbers quoted here are those of its text.
- margay's paced sender starts pacing with its first RTT sample. The paper does not say when its timer starts.

## How to run

```console
$ cargo run --release --features mimalloc --example enachescu_2006
$ cargo run --release --features mimalloc --example enachescu_2006 -- reno 40 100 10 1000 32 100 300 1
$ ns reproductions/enachescu-2006/ns-2.tcl 40 100 10 1000 32 100 300 1
```
