# pFabric

[pFabric](https://people.csail.mit.edu/alizadeh/papers/pfabric-sigcomm13.pdf) (Alizadeh et al., SIGCOMM 2013) serves the flow with the least left first at every port, and otherwise does almost nothing: a packet has what is left of its flow as its rank, a switch of 36 kB a port sends the least rank and drops the greatest, and a sender starts with a BDP and finds losses by a short RTO alone. On the same flows margay and the simulator of the pHost authors agree on the mean flow completion time (FCT) within 0.2%, and most of the paper's numbers hold in margay, among them how near pFabric comes to an ideal scheduler.

## What was run

margay is `examples/pfabric_2013.rs`. pFabric there is what its authors made it, TCP with most of it taken away: the sender of `src/model/tcp.rs` with SACK and `Recovery::Timeout`, a fixed RTO of 45 µs and ranked packets, over queues with `QueueDiscipline::Pfabric` in switches and hosts, and switches that spray packets round-robin. The values are the preset `pfabric-2013`.

The network is the paper's: 144 hosts at 10 Gb/s in 9 racks, 4 spine switches at 40 Gb/s, and an RTT of 14.8 µs over a spine, of which 10 µs are spent in the hosts. Flows have the sizes of the paper's web search or data mining cluster and arrive as a Poisson process, for 200 or 400 ms. The ideal is the paper's Algorithm 1: at every moment both ends of a flow belong to the one with the least left. FCT is given over that of the same flow in an empty network.

## Against a second simulator

[YAPS](https://github.com/NetSys/simulator) is the simulator of pHost (Gao et al., CoNEXT 2015), which has a pFabric. [yaps.sh](yaps.sh) runs it at commit `179b64ef` on the flows that margay wrote. For this comparison the hosts add no delay, as in YAPS.

| Workload, load | Flows | Mean FCT, YAPS | margay | Over an empty network, YAPS | margay | 99th up to 100 kB, YAPS | margay |
| --- | --- | --- | --- | --- | --- | --- | --- |
| Web search, 60% | 1,282 | 1,706.7 µs | 1,708.3 µs | 1.200 | 1.200 | 1.51 | 1.46 |
| Web search, 80% | 1,697 | 2,153.1 µs | 2,151.3 µs | 1.279 | 1.279 | 1.57 | 1.57 |
| Data mining, 60% | 285 | 3,576.0 µs | 3,576.0 µs | 1.285 | 1.287 | 1.90 | 1.69 |

The median ratio of the FCT of a flow in the two is between 1.0000 and 1.0003.

## Against the paper

FCT over that of an empty network, mean of all flows and of those above 10 MB, and mean and 99th percentile of those up to 100 kB. DCTCP has the paper's settings: 225 kB a port, marks above 22.5 kB, no fast retransmit, and the same spraying.

Web search:

| Load | All, ideal | pFabric | DCTCP | Up to 100 kB, ideal | pFabric | DCTCP | 99th, ideal | pFabric | DCTCP | Above 10 MB, ideal | pFabric | DCTCP |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| 10% | 1.02 | 1.04 | 1.33 | 1.00 | 1.02 | 1.36 | 1.00 | 1.12 | 4.90 | 1.14 | 1.15 | 1.20 |
| 20% | 1.05 | 1.08 | 1.61 | 1.00 | 1.03 | 1.60 | 1.00 | 1.14 | 5.89 | 1.36 | 1.40 | 1.40 |
| 30% | 1.07 | 1.12 | 1.94 | 1.00 | 1.05 | 1.88 | 1.05 | 1.18 | 6.54 | 1.59 | 1.65 | 1.71 |
| 40% | 1.11 | 1.17 | 2.28 | 1.00 | 1.06 | 2.11 | 1.17 | 1.22 | 7.39 | 1.90 | 2.04 | 2.11 |
| 50% | 1.16 | 1.24 | 2.67 | 1.01 | 1.08 | 2.37 | 1.25 | 1.30 | 8.09 | 2.36 | 2.58 | 2.59 |
| 60% | 1.21 | 1.30 | 3.15 | 1.01 | 1.09 | 2.67 | 1.29 | 1.32 | 9.28 | 3.01 | 3.39 | 3.17 |
| 70% | 1.27 | 1.39 | 3.72 | 1.01 | 1.10 | 2.98 | 1.30 | 1.39 | 10.32 | 3.66 | 4.10 | 3.85 |
| 80% | 1.34 | 1.49 | 4.41 | 1.01 | 1.11 | 3.29 | 1.33 | 1.38 | 11.72 | 4.46 | 5.12 | 4.76 |

Data mining:

| Load | All, ideal | pFabric | DCTCP | Up to 100 kB, ideal | pFabric | DCTCP | 99th, ideal | pFabric | DCTCP | Above 10 MB, ideal | pFabric | DCTCP |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| 10% | 1.00 | 1.01 | 1.12 | 1.00 | 1.01 | 1.10 | 1.00 | 1.08 | 2.64 | 1.03 | 1.04 | 1.08 |
| 20% | 1.00 | 1.02 | 1.26 | 1.00 | 1.02 | 1.24 | 1.00 | 1.12 | 3.33 | 1.04 | 1.05 | 1.16 |
| 30% | 1.00 | 1.03 | 1.40 | 1.00 | 1.02 | 1.36 | 1.00 | 1.14 | 3.40 | 1.09 | 1.10 | 1.37 |
| 40% | 1.01 | 1.04 | 1.52 | 1.00 | 1.03 | 1.46 | 1.00 | 1.15 | 3.69 | 1.14 | 1.15 | 1.46 |
| 50% | 1.01 | 1.04 | 1.61 | 1.00 | 1.04 | 1.54 | 1.00 | 1.16 | 3.61 | 1.19 | 1.20 | 1.60 |
| 60% | 1.01 | 1.05 | 1.71 | 1.00 | 1.04 | 1.62 | 1.00 | 1.17 | 3.85 | 1.21 | 1.23 | 1.78 |
| 70% | 1.01 | 1.06 | 1.81 | 1.00 | 1.05 | 1.71 | 1.00 | 1.19 | 4.01 | 1.24 | 1.26 | 1.85 |
| 80% | 1.01 | 1.06 | 1.90 | 1.00 | 1.06 | 1.77 | 1.00 | 1.20 | 4.27 | 1.27 | 1.29 | 1.96 |

The table compares what the paper says in its text with these numbers.

| | Paper | margay |
| --- | --- | --- |
| Mean above the ideal, web search | 0.7% to 17.8% | 1.5% to 11.1% |
| Mean above the ideal, data mining | 1.7% to 10.6% | 0.7% to 5.1% |
| Mean above the ideal up to 100 kB, both | 1.3% to 13.4% | 0.7% to 10.0% |
| 99th percentile above the ideal up to 100 kB, both | 3.3% to 29% | 2.4% to 19.9% |
| Flows above 10 MB, web search at 80% load, above the ideal | about 30% | 14.8%, or 22.5% with no limit on the window |
| Packets dropped inside the network, web search at 80% load | about 4.3% | 0.94%, or 1.07% with no limit |
| Loss rate with 50 large flows to one host, no probe mode | 4.8% to 38.5% as flows are added | 5.1% with 5 flows, 39.7% with 50 |
| A request for 100 MB from 50 hosts at once | 81.1 ms where 80 ms is ideal, 1.4% above | 83.6 ms where 82.2 is, 1.7% above |

The window has a limit of 15 packets here, which YAPS has and the paper does not mention. Without it slow start grows past the queue of the sender's own port, and the mean over all flows rises by 4% to 5%.

## Differences

- The drop rate at 80% load is a quarter of the paper's, and the large flows do better than its. This is not traced, and the authors' code for ns-2 is not at hand.
- The probe mode, which a sender enters after five timeouts in a row, is not written. The paper shows it lowering the loss rate of the 50 flows to under 5.5%.
- PDQ, which the paper compares with, is not written.

## Time taken

The table shows wall time for the whole program, one run each, on one core of the machine of [performance.md](../../docs/performance.md).

| Workload, load | YAPS | margay | Ratio |
| --- | --- | --- | --- |
| Web search, 60% | 3.83 s | 1.25 s | 3.1 |
| Web search, 80% | 5.65 s | 1.86 s | 3.0 |
| Data mining, 60% | 1.01 s | 0.47 s | 2.2 |

## To run it again

```console
$ cargo run --release --features mimalloc --example pfabric_2013 -- load=800 ms=200
$ cargo run --release --features mimalloc --example pfabric_2013 -- load=800 ms=200 scheme=ideal
$ cargo run --release --features mimalloc --example pfabric_2013 -- incast=50,2000000
$ cargo run --release --features mimalloc --example pfabric_2013 -- incast=50,1000000000 until=50
$ cargo run --release --features mimalloc --example pfabric_2013 -- ms=20 host=0 write=flows.txt each=1
$ reproductions/pfabric-2013/yaps.sh flows.txt
```
