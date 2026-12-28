# ABM

[ABM](https://doi.org/10.1145/3544216.3544252) (Addanki et al., SIGCOMM 2022) manages the shared buffer of a switch. The threshold of a queue is α times the free buffer, as with dynamic thresholds, divided by the number of congested queues of the same class and multiplied by the share of its link at which the queue drains. The paper compares ABM with dynamic thresholds (DT), flow-aware buffers (FAB) and complete sharing (CS) under web search traffic and incast. With 256 hosts in margay, ABM lowers the 99th percentile FCT of incast flows by 90% at 40% load and by 94% at 80% load. The paper reports 90% and 94%.

## Setup

Each leaf switch has 32 hosts and one link to each of 8 spines. All links have 10 Gb/s and 10 µs of delay, so the uplinks are oversubscribed 4:1 and the base RTT is 80 µs. The ports of a switch share 3.9 MB. Hosts start web search flows to other racks as Poisson processes, at 20% to 80% load on the uplinks. Each host also queries the 32 hosts of another rack, twice a second on average, and they answer at the same time with 30% of a switch buffer in total. All flows use CUBIC with a minimum RTO of 10 ms.

The reference is the authors' [ns3-datacenter](https://github.com/inet-tub/ns3-datacenter) at commit `4dd55d8`, run by [ns-3.sh](ns-3.sh). margay is `examples/abm_2022.rs` with the presets [`abm-2022`](../../src/model/presets/abm-2022.md) and [`ns3-datacenter-4dd55d8`](../../src/model/presets/ns3-datacenter-4dd55d8.md). Its CUBIC is written after `TcpCubic` in ns-3.39, which has no Reno-friendly region, and losses are found and repaired by SACK as there (RFC 6675).

An FCT slowdown is the FCT over 1 base RTT plus the transmission time of the flow at 10 Gb/s.

## Same flows as ns-3

The authors' scripts have 64 hosts in 2 racks. The table shows FCT slowdowns for arrivals over 300 ms. margay's entries are ranges over 5 seeds, which give the flows other paths.

| Load | Buffer | Simulator | Incast flows, 99% | Flows up to 100 kB, 99% | Flows from 1 MB, median |
| --- | --- | --- | --- | --- | --- |
| 40% | DT | ns-3 | 115.8 | 9.6 | 1.62 |
| | | margay | 105.5 to 119.3 | 8.9 to 11.5 | 1.46 to 1.64 |
| | FAB | ns-3 | 117.7 | 9.7 | 1.62 |
| | | margay | 105.7 to 116.1 | 9.0 to 10.9 | 1.46 to 1.63 |
| | CS | ns-3 | 98.8 | 12.7 | 1.62 |
| | | margay | 17.4 to 131.7 | 12.6 to 18.5 | 1.43 to 1.67 |
| | ABM | ns-3 | 10.3 | 5.7 | 1.68 |
| | | margay | 10.2 to 10.8 | 4.8 to 5.2 | 1.51 to 1.64 |
| 80% | DT | ns-3 | 213.5 | 21.2 | 4.33 |
| | | margay | 206.1 to 212.8 | 17.9 to 114.3 | 3.59 to 3.97 |
| | FAB | ns-3 | 140.1 | 19.6 | 4.52 |
| | | margay | 115.4 to 118.7 | 14.6 to 21.9 | 3.57 to 3.90 |
| | CS | ns-3 | 148.1 | 21.7 | 4.55 |
| | | margay | 133.0 to 188.4 | 18.4 to 19.9 | 3.65 to 3.89 |
| | ABM | ns-3 | 10.1 | 5.8 | 4.78 |
| | | margay | 10.0 to 10.2 | 3.9 to 4.5 | 3.91 to 4.29 |

An incast flow that loses the end of its window waits for the RTO, and 10 ms is a slowdown of about 90. Under DT, FAB and CS more than 1% of the incast flows do, except for 1 seed of CS at 40% load. ABM admits the first RTT of every flow with a larger α and keeps the queues of the others short, so the 99th percentile stays near 9.4, the slowdown of the last of 32 answers on an idle link. At 20% load with arrivals over 3 s, the 99th percentile of incast flows is 103.2 in ns-3 and 101.9 to 103.6 in margay under DT, and 9.7 and 9.8 to 9.9 under ABM.

## The paper's experiment

The table shows the 99th percentile of the FCT slowdown with 256 hosts in 8 racks, over all flows of 5 seeds. A reduction is that of ABM against the mean of the other 3. The paper's mean includes a fourth scheme, IB, which margay does not have.

| Flows | Load | DT | FAB | CS | ABM | Reduction | Paper |
| --- | --- | --- | --- | --- | --- | --- | --- |
| Incast | 20% | 100.0 | 100.7 | 12.9 | 10.4 | 85% | 12.6% |
| Incast | 40% | 112.6 | 114.7 | 103.1 | 10.5 | 90% | 90.1% |
| Incast | 80% | 213.2 | 128.3 | 156.4 | 10.7 | 94% | 94% |
| Up to 100 kB | 20% | 9.4 | 9.5 | 11.4 | 6.9 | 31% | 32% |
| Up to 100 kB | 80% | 93.0 | 83.0 | 33.6 | 6.2 | 91% | 76% |

At 20% load about 1% of the incast flows under DT and FAB have a timeout, so the 99th percentile ranges from 21 to 102 between seeds, and the first row says little. The same holds for short flows at 80% load, where it ranges from 29 to 101. For short flows at 20% load the paper gives 30.7% against DT and FAB, 38.5% against CS and 28.9% against IB. margay has 27%, 27% and 39%.

## What counts as a congested queue

The paper counts a queue as congested from 90% of its threshold on (Section 3.1). The authors' simulator counts every queue in proportion to its length, and in full from 28 kB on. The tables above use the simulator's rule. With the rule of the text (`buffer=abm`), the 99th percentile of short flows is 9.4 at 20% load and 13.7 at 80%, a reduction of 7% and 80%, and that of incast flows is 11.4 to 14.5. The paper's result for short flows at 20% load therefore needs the simulator's rule. The simulator also has α = 1,024 for the first RTT where the paper has 64, which makes no difference here.

## Differences

- Flows from 1 MB have a median from 12% lower to 3% higher in margay at 40% load, and 8% to 21% lower at 80% load. That is not traced.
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
