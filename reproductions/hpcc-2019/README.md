# HPCC

[HPCC](https://liyuliang001.github.io/projects/hpcc/index.html) (Li et al., SIGCOMM 2019) sets a flow's rate from the utilization of each link on its path, which the switches write into every packet. The paper compares it with DCQCN, TIMELY and DCTCP by flow completion time (FCT) on a fat tree, in an ns-3 that its authors [published](https://github.com/alibaba-edu/High-Precision-Congestion-Control). On the same flows the mean FCT slowdown in margay is within 3% of ns-3 for each algorithm at both loads, and margay takes a sixteenth to a twenty-fourth of the time.

## What was run

margay is `examples/hpcc_2019.rs`, which reads the topology and flow files of that simulator. The reference is that simulator as the PowerTCP authors carry it on ([ns3-datacenter](https://github.com/inet-tub/ns3-datacenter) at commit `4dd55d8`), because it still builds, with the settings that the HPCC authors' `run.py` gives at 100 Gb/s. [ns-3.sh](ns-3.sh) runs it. The settings are the preset `hpcc-2019`.

The network is the authors' `fat.txt`: 320 hosts at 100 Gb/s and 56 switches with 400 Gb/s between them, 1 µs a link, 32 MiB of shared buffer in each switch, and PFC. Flow sizes are those of the web search workload the authors use. They arrive as a Poisson process for 2 ms at 30% and at 50% load, 1,375 and 2,297 flows. The flow files are written by the example itself, and both simulators read the same file.

## Results

FCT slowdown is the FCT of a flow over what it would be alone. Both simulators work out the second number, and they agree on it for every flow to the nanosecond. The table gives ns-3 and then the range of margay over three seeds. ns-3 has one seed, which its paths and its marks come from.

The first table is at 50% load.

| Algorithm | Flows | Mean, ns-3 | Mean, margay | 95th, ns-3 | 95th, margay | 99th, ns-3 | 99th, margay |
| --- | --- | --- | --- | --- | --- | --- | --- |
| HPCC | up to 10 kB | 1.06 | 1.06 to 1.07 | 1.25 | 1.27 to 1.31 | 1.66 | 1.72 to 1.84 |
| | up to 100 kB | 1.23 | 1.23 | 1.73 | 1.71 | 2.32 | 2.25 to 2.42 |
| | up to 1 MB | 1.76 | 1.75 to 1.76 | 3.39 | 3.33 to 3.43 | 4.56 | 4.39 to 4.57 |
| | larger | 2.20 | 2.17 to 2.21 | 4.12 | 4.11 to 4.28 | 6.28 | 6.19 to 6.60 |
| DCTCP | up to 10 kB | 1.31 | 1.32 to 1.33 | 2.55 | 2.64 to 2.71 | 3.87 | 3.88 to 3.91 |
| | up to 100 kB | 1.38 | 1.40 | 2.57 | 2.61 to 2.65 | 3.46 | 3.33 to 3.49 |
| | up to 1 MB | 1.76 | 1.79 | 3.70 | 3.68 to 3.74 | 4.44 | 4.38 to 4.56 |
| | larger | 1.98 | 2.02 | 3.65 | 3.67 to 3.77 | 6.34 | 6.11 to 6.39 |
| DCQCN | up to 10 kB | 1.57 | 1.61 to 1.69 | 5.24 | 5.21 to 5.69 | 7.74 | 7.97 to 10.25 |
| | up to 100 kB | 1.59 | 1.60 to 1.63 | 4.56 | 4.45 to 4.68 | 7.01 | 7.33 to 8.09 |
| | up to 1 MB | 1.79 | 1.80 to 1.85 | 4.63 | 4.16 to 4.59 | 6.58 | 6.27 to 6.78 |
| | larger | 2.48 | 2.49 to 2.52 | 5.17 | 5.15 to 5.42 | 6.92 | 6.68 to 6.89 |
| TIMELY | up to 10 kB | 1.96 | 1.92 to 2.00 | 7.91 | 7.21 to 8.56 | 13.52 | 12.92 to 14.22 |
| | up to 100 kB | 1.79 | 1.78 to 1.83 | 5.44 | 5.49 to 5.63 | 14.15 | 12.62 to 14.41 |
| | up to 1 MB | 1.75 | 1.74 to 1.78 | 3.92 | 3.78 to 4.00 | 7.16 | 5.50 to 7.12 |
| | larger | 2.65 | 2.70 to 2.73 | 6.51 | 6.83 to 7.02 | 8.70 | 8.66 to 9.49 |

The second has all flows together, at both loads.

| Load | Algorithm | Mean, ns-3 | Mean, margay | 95th, ns-3 | 95th, margay | 99th, ns-3 | 99th, margay |
| --- | --- | --- | --- | --- | --- | --- | --- |
| 30% | HPCC | 1.38 | 1.37 | 2.51 | 2.45 to 2.50 | 3.73 | 3.50 to 3.61 |
| | DCTCP | 1.36 | 1.38 | 2.47 | 2.53 | 3.20 | 3.19 |
| | DCQCN | 1.52 | 1.53 to 1.54 | 3.63 | 3.58 to 3.72 | 5.56 | 5.27 to 5.40 |
| | TIMELY | 1.66 | 1.67 to 1.68 | 4.63 | 4.45 to 4.63 | 8.26 | 8.16 to 8.55 |
| 50% | HPCC | 1.57 | 1.56 to 1.57 | 3.16 | 3.05 to 3.17 | 4.78 | 4.59 to 4.80 |
| | DCTCP | 1.61 | 1.63 | 3.13 | 3.19 to 3.22 | 4.55 | 4.50 to 4.59 |
| | DCQCN | 1.88 | 1.90 to 1.93 | 4.95 | 4.90 to 5.13 | 7.23 | 7.28 to 7.81 |
| | TIMELY | 2.06 | 2.08 to 2.09 | 6.03 | 6.13 to 6.18 | 10.61 | 10.25 to 11.72 |

The authors sum up their result as completion times up to 95% shorter than with DCQCN and TIMELY. Here HPCC's gain is largest where they find it, in the tail of short flows: at 50% load the 99th percentile of flows up to 10 kB is 79% lower than with DCQCN and 88% lower than with TIMELY in ns-3, and 78% to 83% and 86% to 88% lower in margay.

## Where ACKs wait

`run.py` sets `ACK_HIGH_PRIO` for DCQCN and TIMELY, to put ACKs ahead of data. In the program that reads it the setting reaches the hosts and not the switches, so an ACK waits behind data at every switch. That matters for these two, because the rate of TIMELY follows the RTT and the flows of both are timed by their ACKs. Both sides of the tables have ACKs behind data at switches, `ack=1` in margay's example. With ACKs first at switches too, which `ACKS_FIRST=1` does in ns-3 and is margay's default, flows up to 10 kB at 50% load have a mean slowdown with DCQCN of 1.32 in ns-3 and 1.32 to 1.36 in margay, where the tables have 1.57 and 1.61 to 1.69.

## Differences

- DCTCP is 1% to 2% slower in margay at every size. This is not traced.
- The 99th percentile of DCQCN's flows up to 100 kB is higher in margay at 50% load, 7.3 to 8.1 against 7.0, and lower at 30%, 4.9 against 5.5. A handful of flows decides it, and ns-3 has one seed.
- One flow of 2,297 in ns-3 and one to three in margay had not ended with DCQCN at 12 ms, when the runs stop. They are left out.
- Hadoop flows, 70% load and the testbed of the paper were not run.

## Time taken

The table shows CPU time for the whole program at 50% load, on one core of the machine of [performance.md](../../docs/performance.md).

| Algorithm | ns-3 | margay | Ratio |
| --- | --- | --- | --- |
| HPCC | 98.6 s | 6.1 s | 16 |
| DCTCP | 99.7 s | 4.3 s | 23 |
| DCQCN | 94.0 s | 4.2 s | 22 |
| TIMELY | 100.5 s | 4.1 s | 24 |

## To run it again

```console
$ cargo run --release --features mimalloc --example hpcc_2019 -- fat.txt flows load=50 >web50.txt
$ reproductions/hpcc-2019/ns-3.sh fat.txt web50.txt hpcc 12
$ cargo run --release --features mimalloc --example hpcc_2019 -- fat.txt web50.txt hpcc until=12000
$ cargo run --release --features mimalloc --example hpcc_2019 -- fat.txt web50.txt dcqcn until=12000 ack=1
```

`fat.txt` is `simulation/mix/fat.txt` of the HPCC repository. Both programs print a line for each flow: source, destination, size, start and FCT in nanoseconds, and the least FCT there can be.
