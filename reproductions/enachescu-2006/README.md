# Routers with very small buffers

[Enachescu, Ganjali, Goel, McKeown and Roughgarden](https://doi.org/10.1109/INFOCOM.2006.240) (INFOCOM 2006) argue that a core router needs buffers of ten or twenty packets, if packets do not arrive in bursts: because senders pace them, or because slow access links do. Their evidence is a theorem and ns-2 simulations. margay and ns-2.35 give the same throughput within 0.02 for every buffer from 2 to 200 packets, and the claims of the paper's Figures 1, 3, 4 and 5(b) hold in margay.

## What was run

margay is `examples/enachescu_2006.rs` with the preset `enachescu-2006`, and ns-2 is [ns-2.tcl](ns-2.tcl). Long TCP flows, with packets of 1,000 bytes and at most 32 of them in flight, share a link behind a drop-tail buffer. The paper gives an RTT of 100 ms on average with a random part. Here the RTTs are spread evenly from 80 to 120 ms, the same in both simulators. The sender is NewReno, and paced TCP is the same sender with its window spread over an RTT. Throughput is counted from 100 to 300 s, where the paper counts from 200 to 1,000 s.

## Buffer size

40 flows share 100 Mb/s, the paper's Figure 1. The table gives the share of the link in use, over three seeds.

| Buffer, packets | NewReno, ns-2.35 | NewReno, margay | Paced, margay |
| --- | --- | --- | --- |
| 1 | 0.05 | 0.11 | 0.21 |
| 2 | 0.14 to 0.15 | 0.14 | 0.37 |
| 5 | 0.25 | 0.24 | 0.67 |
| 10 | 0.34 to 0.35 | 0.34 | 0.92 |
| 20 | 0.45 to 0.46 | 0.44 to 0.45 | 0.96 |
| 50 | 0.62 to 0.63 | 0.61 to 0.62 | 1.00 |
| 70 | 0.69 to 0.70 | 0.68 to 0.70 | 1.00 |
| 90 | 0.76 to 0.77 | 0.74 to 0.75 | 1.00 |
| 100 | 0.79 | 0.78 to 0.80 | 1.00 |
| 120 | 1.00 | 1.00 | 1.00 |

The paper says that Reno needs about 100 packets for a throughput of 0.8, and paced TCP 10. Both simulators put the first at 100. At 120 packets no flow loses anything any more, and all 40 stay at their largest window.

Behind one packet of buffer most losses end in an RTO. ns-2 without timestamps keeps a doubled RTO until it has a new RTT sample, and margay has one with every ACK, so its flows come back sooner.

## Many flows, and slow access links

The load is 80%, the buffer 10 packets, and the link grows with the number of flows, as in Figure 3.

| Flows | NewReno, ns-2.35 | NewReno, margay | Paced, margay | Access links of 5 Mb/s, ns-2.35 | margay |
| --- | --- | --- | --- | --- | --- |
| 10 | 0.30 | 0.31 | 0.80 | 0.63 | 0.62 |
| 40 | 0.30 | 0.29 | 0.80 | 0.76 | 0.75 |
| 100 | 0.30 | 0.29 | 0.76 | 0.76 | 0.76 |
| 200 | 0.30 | 0.30 | 0.74 | 0.75 | 0.74 |
| 400 | 0.32 | 0.31 | 0.73 | 0.74 | 0.74 |

In the paper paced TCP stays around 0.7 whatever the number of flows and Reno around 0.2, and slow access links do the same for Reno as pacing. margay agrees, with Reno at 0.3.

## More load than the link has

Paced flows on 100 Mb/s, as in Figure 4, where 40 flows are 100% load.

| Buffer, packets | 20 flows | 40 | 100 | 200 |
| --- | --- | --- | --- | --- |
| 1 | 0.16 | 0.21 | 0.29 | 0.35 |
| 5 | 0.50 | 0.67 | 0.76 | 0.83 |
| 10 | 0.52 | 0.93 | 0.93 | 0.95 |
| 20 | 0.52 | 0.96 | 0.89 | 0.94 |
| 50 | 0.52 | 1.00 | 0.88 | 0.93 |
| 100 | 0.52 | 1.00 | 0.90 | 0.93 |
| 1,000 | 0.52 | 1.00 | 0.99 | 1.00 |

The paper finds about 0.5 with 20 flows and 0.8 to 0.9 with 40. With 100 and 200 it finds a throughput that dips for buffers of 15 to 100 packets, because the flows fall partly into step, and never goes below 0.8. margay has that dip too, with 100 flows from 0.93 at 10 packets down to 0.88 at 50.

## Faster access links

Reno with windows of up to 10,000 packets on a link of 1 Gb/s with 10 packets of buffer, as in Figure 5(b). The table gives the share of the link in use.

| Access links, Mb/s | 1 | 2 | 4 | 6 | 8 | 10 | 12 | 14 | 16 | 18 |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| 100 flows | 0.10 | 0.20 | 0.40 | 0.60 | 0.80 | 1.00 | 0.86 | 0.79 | 0.79 | 0.78 |
| 200 flows | 0.20 | 0.40 | 0.80 | 0.83 | 0.80 | 0.81 | 0.80 | 0.79 | 0.79 | 0.78 |

As in the paper throughput rises with the access links until the shared link is full, and then falls slowly, because faster access links space packets less.

## Differences

- The paper's own curves are plots, so its numbers here are those of its text.
- margay's paced TCP starts to pace with its first RTT sample. The paper does not say how its timer starts.
- This comparison found an error in margay, which is corrected: its NewReno restarted the RTO with every partial ACK, where RFC 6582 does so with the first alone.

## Time taken

40 flows of NewReno on 100 Mb/s for 300 s, on one core of the machine of [performance.md](../../docs/performance.md), take ns-2.35 2.04 s and margay 0.43 s behind 10 packets, and 4.72 s and 1.12 s behind 100. That is 4.7 and 4.2 times.

## To run it again

```console
$ cargo run --release --features mimalloc --example enachescu_2006
$ cargo run --release --features mimalloc --example enachescu_2006 -- reno 40 100 10 1000 32 100 300 1
$ ns reproductions/enachescu-2006/ns-2.tcl 40 100 10 1000 32 100 300 1
```
