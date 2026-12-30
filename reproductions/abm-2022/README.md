# ABM

[ABM](https://doi.org/10.1145/3544216.3544252) (Addanki et al., SIGCOMM 2022) manages the shared buffer of a switch. The threshold of a queue is α times the free buffer, as with dynamic thresholds, divided by the number of congested queues of the same class and multiplied by the share of its link at which the queue drains. The paper compares ABM with dynamic thresholds (DT), flow-aware buffers (FAB) and complete sharing (CS) under web search traffic and incast. With 256 hosts in margay, ABM lowers the 99th percentile FCT of incast flows by 90% at 40% load and by 92% at 80% load. The paper reports 90% and 94%.

## Setup

Each leaf switch has 32 hosts and one link to each of 8 spines. All links have 10 Gb/s and 10 µs of delay, so the uplinks are oversubscribed 4:1 and the base RTT is 80 µs. The ports of a switch share 3.9 MB. Hosts start web search flows to other racks as Poisson processes, at 20% to 80% load on the uplinks. Each host also queries the 32 hosts of another rack, twice a second on average, and they answer at the same time with 30% of a switch buffer in total. All flows use CUBIC with a minimum RTO of 10 ms.

The reference is the authors' [ns3-datacenter](https://github.com/inet-tub/ns3-datacenter) at commit `4dd55d8`, run by [ns-3.sh](ns-3.sh). margay is `examples/abm_2022.rs` with the presets [`abm-2022`](../../src/model/presets/abm-2022.md) and [`ns3-datacenter-4dd55d8`](../../src/model/presets/ns3-datacenter-4dd55d8.md). Its CUBIC is written after `TcpCubic` in ns-3.39, which has no Reno-friendly region, and losses are found and repaired by SACK as there (RFC 6675).

An FCT slowdown is the FCT over 1 base RTT plus the transmission time of the flow at 10 Gb/s.

## Same flows as ns-3

The authors' scripts have 64 hosts in 2 racks. The table shows FCT slowdowns for arrivals over 300 ms. margay's entries are ranges over 5 seeds, which give the flows other paths.

| Load | Buffer | Simulator | Incast flows, 99% | Flows up to 100 kB, 99% | Flows from 1 MB, median |
| --- | --- | --- | --- | --- | --- |
| 40% | DT | ns-3 | 115.8 | 9.6 | 1.62 |
| | | margay | 107.0 to 110.0 | 8.2 to 10.7 | 1.62 to 1.75 |
| | FAB | ns-3 | 117.7 | 9.7 | 1.62 |
| | | margay | 109.5 to 115.9 | 8.5 to 11.1 | 1.62 to 1.75 |
| | CS | ns-3 | 98.8 | 12.7 | 1.62 |
| | | margay | 18.3 to 104.6 | 13.2 to 17.6 | 1.63 to 1.77 |
| | ABM | ns-3 | 10.3 | 5.7 | 1.68 |
| | | margay | 10.0 to 10.5 | 4.8 to 5.7 | 1.65 to 1.77 |
| 80% | DT | ns-3 | 213.5 | 21.2 | 4.33 |
| | | margay | 123.7 to 222.6 | 26.9 to 97.9 | 4.20 to 4.53 |
| | FAB | ns-3 | 140.1 | 19.6 | 4.52 |
| | | margay | 121.1 to 140.4 | 14.8 to 28.1 | 3.94 to 4.69 |
| | CS | ns-3 | 148.1 | 21.7 | 4.55 |
| | | margay | 130.1 to 137.6 | 18.1 to 21.3 | 4.21 to 4.48 |
| | ABM | ns-3 | 10.1 | 5.8 | 4.78 |
| | | margay | 10.0 to 10.3 | 4.4 to 4.7 | 4.23 to 4.55 |

An incast flow that loses the end of its window waits for the RTO, and 10 ms is a slowdown of about 90. Under DT, FAB and CS more than 1% of the incast flows do. ABM admits the first RTT of every flow with a larger α and keeps the queues of the others short, so the 99th percentile stays near 9.4, the slowdown of the last of 32 answers on an idle link. At 20% load with arrivals over 3 s, the 99th percentile of incast flows is 103.2 in ns-3 and 102.2 to 103.5 in margay under DT, and 9.7 and 9.8 to 9.9 under ABM.

## The paper's experiment

The table shows the 99th percentile of the FCT slowdown with 256 hosts in 8 racks, over all flows of 5 seeds. A reduction is that of ABM against the mean of the other 3. The paper's mean includes a fourth scheme, IB, which margay does not have.

| Flows | Load | DT | FAB | CS | ABM | Reduction | Paper |
| --- | --- | --- | --- | --- | --- | --- | --- |
| Incast | 20% | 38.5 | 27.2 | 12.7 | 10.4 | 60% | 12.6% |
| Incast | 40% | 112.7 | 113.6 | 99.9 | 10.8 | 90% | 90.1% |
| Incast | 80% | 142.8 | 133.5 | 153.2 | 10.8 | 92% | 94% |
| Up to 100 kB | 20% | 9.4 | 9.4 | 11.4 | 7.0 | 31% | 32% |
| Up to 100 kB | 80% | 84.0 | 27.7 | 34.0 | 6.7 | 86% | 76% |

At 20% load about 1% of the incast flows under DT and FAB have a timeout, so the 99th percentile ranges from 12 to 102 between seeds, and the first row says little. For short flows at 80% load it ranges from 34 to 94 under DT. For short flows at 20% load the paper gives 30.7% against DT and FAB, 38.5% against CS and 28.9% against IB. margay has 26% against DT and FAB and 39% against CS.

## What counts as a congested queue

The paper counts a queue as congested from 90% of its threshold on (Section 3.1). The authors' simulator counts every queue in proportion to its length, and in full from 28 kB on. The tables above use the simulator's rule. With the rule of the text (`buffer=abm`), the 99th percentile of short flows is 9.2 at 20% load and 14.2 at 80%, a reduction of 9% and 71%, and that of incast flows is 11.2 to 14.2. The paper's result for short flows at 20% load therefore needs the simulator's rule. The simulator also has α = 1,024 for the first RTT where the paper has 64, which makes no difference here.

## Differences

- Under ABM at 80% load the median for flows from 1 MB is 4.23 to 4.55 in margay and 4.78 in ns-3. It is not a matter of paths: on those that the flows take in ns-3, margay has 4.26 to 4.55, and ns-3 with other hashes has 4.71 to 4.79.
- We changed 2 settings of the released program, which has FQ-CoDel at the hosts, and 100 packets at each port below the shared buffer that the buffer management does not count. We use FIFO queues at the hosts and 1 packet. `AS_PUBLISHED=1` runs it as released, where the 99th percentile for incast flows is 108.6 under DT and 11.2 under ABM at 40% load.
- In the released program the queues of a spine that lead to a leaf count in the buffer of that leaf. In margay every switch has a buffer of its own.
- Not run: IB, DCTCP, TIMELY and PowerTCP under ABM, and other sizes of queries.

## How to run

```console
$ cargo run --release --features mimalloc --example abm_2022 -- buffer=dt racks=2 load=40 write=flows.txt
$ reproductions/abm-2022/ns-3.sh flows.txt dt
$ cargo run --release --features mimalloc --example abm_2022 -- buffer=abm-ns3 load=40
```

The first command writes its flows to a file, which `flows=flows.txt` reads. `buffer` is `dt`, `fab`, `cs`, `abm-ns3` or `abm`. The first run of the script fetches ns3-datacenter and builds it in `target/`.
