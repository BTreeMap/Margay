# pFabric

[pFabric](https://people.csail.mit.edu/alizadeh/papers/pfabric-sigcomm13.pdf) (Alizadeh et al., SIGCOMM 2013) decouples flow scheduling from rate control. Packets carry the remaining size of their flow as priority, switches with 36 kB per port send the highest priority first and drop the lowest, and senders start at line rate and recover losses with a small RTO alone. We compare margay with YAPS, the simulator of the pHost authors, on the same flows: the mean flow completion time (FCT) agrees within 0.2%. We then run the paper's experiments. As in the paper, pFabric is close to an ideal scheduler. For large flows it is closer than the paper reports.

## Setup

The network is the paper's: 144 hosts at 10 Gb/s, 9 leaf switches, 4 spine switches with 40 Gb/s links, and an RTT of 14.8 µs across the spine, of which 10 µs are spent in the hosts. Flow sizes follow the web search and data mining workloads, and flows arrive as a Poisson process for 200 or 400 ms. Switches spray packets.

margay is `examples/pfabric_2013.rs` with the preset [`pfabric-2013`](../../src/model/presets/pfabric-2013.md). pFabric is margay's TCP with SACK, no fast retransmit, a fixed RTO of 45 µs, and remaining flow size as rank. DCTCP has the paper's settings: 225 kB per port, marking above 22.5 kB, no fast retransmit. The ideal is the paper's Algorithm 1. FCT is normalized to the FCT of the flow in an idle network.

## Comparison with YAPS

[YAPS](https://github.com/NetSys/simulator) is the simulator of pHost (Gao et al., CoNEXT 2015) and includes pFabric. [yaps.sh](yaps.sh) runs it at commit `179b64ef` on the flows that margay wrote. Hosts add no delay here, as in YAPS.

| Workload, load | Flows | Mean FCT, YAPS | margay | Normalized, YAPS | margay | 99th percentile up to 100 kB, YAPS | margay |
| --- | --- | --- | --- | --- | --- | --- | --- |
| Web search, 60% | 1,282 | 1,706.7 µs | 1,708.3 µs | 1.200 | 1.200 | 1.51 | 1.46 |
| Web search, 80% | 1,697 | 2,153.1 µs | 2,151.3 µs | 1.279 | 1.279 | 1.57 | 1.57 |
| Data mining, 60% | 285 | 3,576.0 µs | 3,576.0 µs | 1.285 | 1.287 | 1.90 | 1.69 |

Flow by flow, the median ratio of the 2 FCTs is between 1.0000 and 1.0003.

## The paper's experiments

The table shows the mean normalized FCT in margay, the metric of the paper's Figure 7.

| Load | Web search, ideal | pFabric | DCTCP | Data mining, ideal | pFabric | DCTCP |
| --- | --- | --- | --- | --- | --- | --- |
| 20% | 1.05 | 1.08 | 1.61 | 1.00 | 1.02 | 1.26 |
| 40% | 1.11 | 1.17 | 2.28 | 1.01 | 1.04 | 1.52 |
| 60% | 1.21 | 1.30 | 3.15 | 1.01 | 1.05 | 1.71 |
| 80% | 1.34 | 1.49 | 4.41 | 1.01 | 1.06 | 1.90 |

The next table has the numbers that the paper gives in its text. Ranges are over loads from 10% to 80%.

| | Paper | margay |
| --- | --- | --- |
| Mean FCT above ideal, web search | 0.7% to 17.8% | 1.5% to 11.1% |
| Mean FCT above ideal, data mining | 1.7% to 10.6% | 0.7% to 5.1% |
| Mean FCT above ideal, flows up to 100 kB | 1.3% to 13.4% | 0.7% to 10.0% |
| 99th percentile above ideal, flows up to 100 kB | 3.3% to 29% | 2.4% to 19.9% |
| Mean FCT above ideal, flows over 10 MB, web search at 80% load | about 30% | 14.8%, or 22.5% without a window limit |
| Drop rate in the fabric, web search at 80% load | about 4.3% | 0.94%, or 1.07% without a window limit |
| Loss rate of long flows to one host without probe mode | 4.8%, rising to 38.5% with 50 flows | 5.1% with 5 flows, 39.7% with 50 |
| Incast of 100 MB from 50 hosts | 81.1 ms, 1.4% above the optimum | 83.6 ms, 1.7% above |

The window limit is 15 packets, as in YAPS. The paper does not mention one. Without it slow start outgrows the queue of the sender's own NIC, and the mean FCT over all flows rises by 4% to 5%.

## Differences

- The drop rate at 80% load is 4x lower than in the paper, and large flows do better. This is not traced: we do not have the authors' ns-2 code.
- The probe mode, which a sender enters after 5 consecutive timeouts, is not implemented. In the paper it lowers the loss rate of the 50 flows to under 5.5%.
- PDQ, which the paper compares with, is not implemented.

## How to run

```console
$ cargo run --release --features mimalloc --example pfabric_2013 -- load=800 ms=200
$ cargo run --release --features mimalloc --example pfabric_2013 -- load=800 ms=200 scheme=ideal
$ cargo run --release --features mimalloc --example pfabric_2013 -- incast=50,2000000
$ cargo run --release --features mimalloc --example pfabric_2013 -- incast=50,1000000000 until=50
$ cargo run --release --features mimalloc --example pfabric_2013 -- ms=20 host=0 write=flows.txt each=1
$ reproductions/pfabric-2013/yaps.sh flows.txt
```
