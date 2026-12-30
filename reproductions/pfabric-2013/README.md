# pFabric

[pFabric](https://people.csail.mit.edu/alizadeh/papers/pfabric-sigcomm13.pdf) (Alizadeh et al., SIGCOMM 2013) decouples flow scheduling from rate control. Packets carry the remaining size of their flow as priority, switches with 36 kB per port send the highest priority first and drop the lowest, and senders start at line rate and recover losses with a small RTO alone. We compare margay with the authors' ns-2 on the same flows: the mean flow completion time (FCT) agrees within 0.6% for pFabric and within 0.3% for DCTCP. We then run the paper's experiments. The mean FCT is 1.1% to 17.4% above that of an ideal scheduler, and 0.7% to 17.8% in the paper.

## Setup

The network is the paper's: 144 hosts at 10 Gb/s, 9 leaf switches, 4 spine switches with 40 Gb/s links, and an RTT of 14.8 µs across the spine, of which 10 µs are spent in the hosts. Flow sizes follow the web search and data mining workloads, and flows arrive as a Poisson process. Switches spray packets.

margay is `examples/pfabric_2013.rs` with the preset [`pfabric-2013`](../../src/model/presets/pfabric-2013.md). pFabric is margay's TCP with SACK, no fast retransmit, a fixed RTO of 45 µs, and remaining flow size as rank. DCTCP has the paper's settings: 225 kB per port, marking above 22.5 kB, no fast retransmit. The ideal is the paper's Algorithm 1. FCT is normalized to the FCT of the flow in an idle network.

## Comparison with the authors' ns-2

The code of pFabric for ns-2 is published with that of [PIAS](../pias-2015/README.md), and [ns-2.sh](../pias-2015/ns-2.sh) runs it with the parameters of pFabric's paper. Flows arrive for 100 ms, 5,340 of them at 50% load and 8,537 at 80%.

| Load | Scheme | Mean FCT, ns-2 | margay | Normalized, ns-2 | margay | Up to 100 kB, ns-2 | margay | Above 10 MB, ns-2 | margay |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| 50% | pFabric | 2.434 ms | 2.419 ms | 1.224 | 1.219 | 1.074 | 1.072 | 2.36 | 2.36 |
| | DCTCP | 3.213 ms | 3.205 ms | 2.257 | 2.241 | 2.119 | 2.101 | 2.46 | 2.46 |
| 80% | pFabric | 3.565 ms | 3.549 ms | 1.413 | 1.406 | 1.106 | 1.101 | 3.64 | 3.63 |
| | DCTCP | 5.137 ms | 5.130 ms | 3.221 | 3.176 | 2.671 | 2.621 | 3.61 | 3.60 |

Flow by flow, the median ratio of the 2 FCTs is between 0.993 and 0.999. The packets dropped agree as well: at 80% load ns-2 drops 250,492 packets in the hosts and 140,561 at the last hop, and margay 253,188 and 139,948. [pHost's page](../phost-2015/README.md) compares pFabric with a second simulator, YAPS.

## Probe mode

A sender whose RTO expires 5 times in a row goes into probe mode: at each RTO it sends 1 byte in place of a packet, until an ACK comes. The table shows the part of all bytes that is dropped when flows of 20 MB go to one host. The paper has 4.8% to 38.5% without probe mode and less than 5.5% for 50 flows with it.

| Flows | Without, ns-2 | margay | With, ns-2 | margay |
| --- | --- | --- | --- | --- |
| 5 | 4.9% | 4.9% | 0.2% | 0.2% |
| 10 | 10.4% | 10.5% | 0.5% | 0.5% |
| 20 | 19.8% | 19.8% | 1.1% | 1.0% |
| 50 | 38.9% | 38.9% | 6.3% | 2.5% |

In the published code probe mode never begins, since nothing reads the option that the scripts set for it. [ns2-pias.patch](../pias-2015/ns2-pias.patch) has the code read it, for `PROBE=5`. The comparison above has it off in both. In margay it lowers the mean normalized FCT at 80% load from 1.406 to 1.401.

## The paper's experiments

The table shows the mean normalized FCT in margay, the metric of the paper's Figure 7. Flows arrive for 1 s.

| Load | Web search, ideal | pFabric | DCTCP | Data mining, ideal | pFabric | DCTCP |
| --- | --- | --- | --- | --- | --- | --- |
| 20% | 1.05 | 1.08 | 1.54 | 1.00 | 1.03 | 1.37 |
| 40% | 1.13 | 1.20 | 2.16 | 1.01 | 1.05 | 1.67 |
| 60% | 1.27 | 1.39 | 3.10 | 1.01 | 1.07 | 1.92 |
| 80% | 1.51 | 1.77 | 5.09 | 1.02 | 1.09 | 2.17 |

The next table has the numbers that the paper gives in its text. Ranges are over loads from 10% to 80%.

| | Paper | margay |
| --- | --- | --- |
| Mean FCT above ideal, web search | 0.7% to 17.8% | 1.5% to 17.4% |
| Mean FCT above ideal, data mining | 1.7% to 10.6% | 1.1% to 6.9% |
| Mean FCT above ideal, flows up to 100 kB | 1.3% to 13.4% | 1.3% to 11.6% |
| 99th percentile above ideal, flows up to 100 kB | 3.3% to 29% | 2.6% to 22.8% |
| Mean FCT above ideal, flows above 10 MB, web search at 80% load | about 30% | 41% |
| Packets dropped at the last hop, web search at 80% load | about 4.3% | 3.5% |
| Incast of 100 MB from 50 hosts | 81.1 ms, 1.4% above the optimum | 83.5 ms, 1.5% above |

At 80% load the queue of long flows still grows after a second, so the results depend on how long flows arrive: with arrivals for 100 ms the mean FCT is 9.5% above ideal, and the last hop drops 1.2% of the packets. The paper does not give the length of its runs.

## Differences

- The 99th percentile up to 100 kB is 1.36 to 1.40 in margay over 4 seeds and 1.57 in ns-2 at 80% load. A flow that finds the connection between its hosts busy opens a new one, and in ns-2 that takes a handshake. Without the 54 of 4,722 flows that do so ns-2 has 1.37.
- With probe mode 50 flows of 20 MB to one host lose 2.5% of all bytes in margay and 6.3% in ns-2. This is not traced.
- PDQ, which the paper compares with, is not implemented.

## How to run

```console
$ cargo run --release --features mimalloc --example pfabric_2013 -- load=800 ms=1000
$ cargo run --release --features mimalloc --example pfabric_2013 -- load=800 ms=1000 scheme=ideal
$ cargo run --release --features mimalloc --example pfabric_2013 -- incast=50,2000000
$ cargo run --release --features mimalloc --example pfabric_2013 -- incast=50,20000000 probe=0 write=flows.txt
$ reproductions/pias-2015/ns-2.sh flows.txt scheme=pfabric paper=pfabric-2013
$ cargo run --release --features mimalloc --example pfabric_2013 -- scheme=dctcp load=800 write=flows.txt each=1
$ reproductions/pias-2015/ns-2.sh flows.txt scheme=dctcp paper=pfabric-2013
```
