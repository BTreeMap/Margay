# HPCC, DCQCN, TIMELY and DCTCP over RoCEv2

[HPCC](https://liyuliang001.github.io/projects/hpcc/index.html) (Li et al., SIGCOMM 2019) sets the rate of a flow from the link utilization that switches write into every packet (INT). The paper compares it with DCQCN, TIMELY and DCTCP on a fat tree, in an ns-3 that its authors [published](https://github.com/alibaba-edu/High-Precision-Congestion-Control). We run the 4 algorithms in margay and in that ns-3 on the same flows. The mean FCT slowdown differs by at most 3% for each algorithm at 30% and 50% load.

## Setup

The network is the authors' `fat.txt`: 320 hosts at 100 Gb/s, 56 switches with 400 Gb/s between them, 1 µs per link, PFC, and 32 MiB of shared buffer per switch. Flow sizes follow the web search workload. Flows arrive as a Poisson process for 2 ms, 1,375 of them at 30% load and 2,297 at 50%.

The reference is the ns-3 of the HPCC authors as the PowerTCP authors maintain it ([ns3-datacenter](https://github.com/inet-tub/ns3-datacenter) at commit `4dd55d8`), because it still builds. [ns-3.sh](ns-3.sh) runs it with the settings of the HPCC authors' `run.py` at 100 Gb/s. margay is `examples/hpcc_2019.rs` with the same settings, the preset [`hpcc-2019`](../../src/model/presets/hpcc-2019.md).

## Results

FCT slowdown is the FCT of a flow over its FCT alone in the network. Both simulators compute the latter, and they agree on it for every flow to the nanosecond. ns-3 has 1 seed, and margay shows the range over 3.

The first table has all flows together.

| Load | Algorithm | Mean, ns-3 | margay | 95th percentile, ns-3 | margay | 99th percentile, ns-3 | margay |
| --- | --- | --- | --- | --- | --- | --- | --- |
| 30% | HPCC | 1.38 | 1.37 | 2.51 | 2.45 to 2.50 | 3.73 | 3.50 to 3.61 |
| | DCTCP | 1.36 | 1.38 | 2.47 | 2.53 | 3.20 | 3.19 |
| | DCQCN | 1.52 | 1.53 to 1.54 | 3.63 | 3.58 to 3.72 | 5.56 | 5.27 to 5.40 |
| | TIMELY | 1.66 | 1.67 to 1.68 | 4.63 | 4.45 to 4.63 | 8.26 | 8.16 to 8.55 |
| 50% | HPCC | 1.57 | 1.56 to 1.57 | 3.16 | 3.05 to 3.17 | 4.78 | 4.59 to 4.80 |
| | DCTCP | 1.61 | 1.63 | 3.13 | 3.19 to 3.22 | 4.55 | 4.50 to 4.59 |
| | DCQCN | 1.88 | 1.90 to 1.93 | 4.95 | 4.90 to 5.13 | 7.23 | 7.28 to 7.81 |
| | TIMELY | 2.06 | 2.08 to 2.09 | 6.03 | 6.13 to 6.18 | 10.61 | 10.25 to 11.72 |

The second breaks the flows at 50% load down by size.

| Algorithm | Flow size | Mean, ns-3 | margay | 99th percentile, ns-3 | margay |
| --- | --- | --- | --- | --- | --- |
| HPCC | up to 10 kB | 1.06 | 1.06 to 1.07 | 1.66 | 1.72 to 1.84 |
| | to 100 kB | 1.23 | 1.23 | 2.32 | 2.25 to 2.42 |
| | to 1 MB | 1.76 | 1.75 to 1.76 | 4.56 | 4.39 to 4.57 |
| | above | 2.20 | 2.17 to 2.21 | 6.28 | 6.19 to 6.60 |
| DCTCP | up to 10 kB | 1.31 | 1.32 to 1.33 | 3.87 | 3.88 to 3.91 |
| | to 100 kB | 1.38 | 1.40 | 3.46 | 3.33 to 3.49 |
| | to 1 MB | 1.76 | 1.79 | 4.44 | 4.38 to 4.56 |
| | above | 1.98 | 2.02 | 6.34 | 6.11 to 6.39 |
| DCQCN | up to 10 kB | 1.57 | 1.61 to 1.69 | 7.74 | 7.97 to 10.25 |
| | to 100 kB | 1.59 | 1.60 to 1.63 | 7.01 | 7.33 to 8.09 |
| | to 1 MB | 1.79 | 1.80 to 1.85 | 6.58 | 6.27 to 6.78 |
| | above | 2.48 | 2.49 to 2.52 | 6.92 | 6.68 to 6.89 |
| TIMELY | up to 10 kB | 1.96 | 1.92 to 2.00 | 13.52 | 12.92 to 14.22 |
| | to 100 kB | 1.79 | 1.78 to 1.83 | 14.15 | 12.62 to 14.41 |
| | to 1 MB | 1.75 | 1.74 to 1.78 | 7.16 | 5.50 to 7.12 |
| | above | 2.65 | 2.70 to 2.73 | 8.70 | 8.66 to 9.49 |

As in the paper, HPCC gains most in the tail of short flows. For flows up to 10 kB its 99th percentile is 79% below DCQCN and 88% below TIMELY in ns-3, and 78% to 83% and 86% to 88% below in margay. The paper reports up to 95%.

## ACK priority

`run.py` sets `ACK_HIGH_PRIO` for DCQCN and TIMELY to prioritize ACKs over data. In the published simulator the setting only takes effect at hosts, so ACKs still queue behind data at every switch. This matters for both algorithms, because their flows are timed by their ACKs and TIMELY reacts to the RTT. The tables have ACKs behind data at switches on both sides (`ack=1` in margay). With ACKs prioritized at switches too (`ACKS_FIRST=1` in ns-3, the default in margay), flows up to 10 kB under DCQCN at 50% load have a mean slowdown of 1.32 in ns-3 and 1.32 to 1.36 in margay.

## Differences

- DCTCP is 1% to 2% slower in margay for every flow size, because ns-3 counts time in whole nanoseconds. A packet of 1,048 bytes takes 83 ns there at 100 Gb/s, not 83.84, and 20 ns at 400 Gb/s, not 20.96. With `ns=1`, which gives margay's links these speeds, the mean slowdown of DCTCP is 1.36 at 30% load and 1.61 at 50%, as in ns-3.
- The 99th percentile of DCQCN for flows up to 100 kB is higher in margay at 50% load (7.3 to 8.1 against 7.0) and lower at 30% (4.9 against 5.5). Few flows decide it, and ns-3 has 1 seed.
- With DCQCN, 1 of 2,297 flows in ns-3 and 1 to 3 in margay had not completed when the runs stop at 12 ms. They are left out.
- Not run: Hadoop flows, 70% load, and the paper's testbed.

## How to run

```console
$ cargo run --release --features mimalloc --example hpcc_2019 -- fat.txt flows load=50 >web50.txt
$ reproductions/hpcc-2019/ns-3.sh fat.txt web50.txt hpcc 12
$ cargo run --release --features mimalloc --example hpcc_2019 -- fat.txt web50.txt hpcc until=12000
$ cargo run --release --features mimalloc --example hpcc_2019 -- fat.txt web50.txt dcqcn until=12000 ack=1
```

`fat.txt` is `simulation/mix/fat.txt` of the HPCC repository. Both programs print one line per flow: source, destination, size, start and FCT in ns, and the FCT alone in the network.
