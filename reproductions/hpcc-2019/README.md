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
| HPCC | up to 10 kB | 1.06 | 1.06 to 1.07 | 1.25 | 1.26 to 1.28 | 1.66 | 1.72 to 1.82 |
| | up to 100 kB | 1.23 | 1.23 | 1.73 | 1.70 | 2.32 | 2.25 to 2.40 |
| | up to 1 MB | 1.76 | 1.75 to 1.76 | 3.39 | 3.40 | 4.56 | 4.36 to 4.52 |
| | larger | 2.20 | 2.16 to 2.20 | 4.12 | 4.12 to 4.24 | 6.28 | 6.20 to 6.84 |
| DCTCP | up to 10 kB | 1.31 | 1.33 | 2.55 | 2.64 to 2.70 | 3.87 | 3.89 to 3.92 |
| | up to 100 kB | 1.38 | 1.40 to 1.41 | 2.57 | 2.63 to 2.65 | 3.46 | 3.33 to 3.52 |
| | up to 1 MB | 1.76 | 1.79 to 1.80 | 3.70 | 3.72 to 3.73 | 4.44 | 4.38 to 4.52 |
| | larger | 1.98 | 2.02 | 3.65 | 3.67 to 3.74 | 6.34 | 6.17 to 6.40 |
| DCQCN | up to 10 kB | 1.57 | 1.63 to 1.66 | 5.24 | 5.18 to 5.65 | 7.74 | 9.10 to 10.12 |
| | up to 100 kB | 1.59 | 1.61 to 1.63 | 4.56 | 4.46 to 4.48 | 7.01 | 7.83 to 8.21 |
| | up to 1 MB | 1.79 | 1.82 to 1.85 | 4.63 | 4.28 to 4.75 | 6.58 | 6.53 to 7.27 |
| | larger | 2.48 | 2.48 to 2.53 | 5.17 | 5.27 to 5.34 | 6.92 | 6.55 to 7.11 |
| TIMELY | up to 10 kB | 1.96 | 1.92 to 2.00 | 7.91 | 7.29 to 7.93 | 13.52 | 11.96 to 14.55 |
| | up to 100 kB | 1.79 | 1.77 to 1.81 | 5.44 | 5.49 | 14.15 | 12.05 to 13.75 |
| | up to 1 MB | 1.75 | 1.72 to 1.78 | 3.92 | 3.81 to 4.02 | 7.16 | 5.34 to 6.54 |
| | larger | 2.65 | 2.71 to 2.73 | 6.51 | 6.82 to 6.90 | 8.70 | 8.53 to 9.12 |

The second has all flows together, at both loads.

| Load | Algorithm | Mean, ns-3 | Mean, margay | 95th, ns-3 | 95th, margay | 99th, ns-3 | 99th, margay |
| --- | --- | --- | --- | --- | --- | --- | --- |
| 30% | HPCC | 1.38 | 1.37 | 2.51 | 2.46 to 2.50 | 3.73 | 3.38 to 3.64 |
| | DCTCP | 1.36 | 1.38 | 2.47 | 2.53 to 2.54 | 3.20 | 3.19 |
| | DCQCN | 1.52 | 1.53 to 1.54 | 3.63 | 3.60 to 3.66 | 5.56 | 5.20 to 5.52 |
| | TIMELY | 1.66 | 1.67 to 1.68 | 4.63 | 4.45 to 4.64 | 8.26 | 8.30 to 8.57 |
| 50% | HPCC | 1.57 | 1.56 to 1.57 | 3.16 | 3.06 to 3.17 | 4.78 | 4.45 to 4.75 |
| | DCTCP | 1.61 | 1.63 to 1.64 | 3.13 | 3.19 to 3.21 | 4.55 | 4.55 to 4.64 |
| | DCQCN | 1.88 | 1.91 to 1.92 | 4.95 | 4.88 to 5.10 | 7.23 | 7.44 to 7.81 |
| | TIMELY | 2.06 | 2.07 to 2.09 | 6.03 | 6.09 to 6.22 | 10.61 | 10.20 to 11.21 |

The authors sum up their result as completion times up to 95% shorter than with DCQCN and TIMELY. Here HPCC's gain is largest where they find it, in the tail of short flows: at 50% load the 99th percentile of flows up to 10 kB is 79% lower than with DCQCN and 88% lower than with TIMELY in ns-3, and 80% to 83% and 85% to 88% lower in margay.

## Where ACKs wait

`run.py` sets `ACK_HIGH_PRIO` for DCQCN and TIMELY, to put ACKs ahead of data. In the program that reads it the setting reaches the hosts and not the switches, so an ACK waits behind data at every switch. That matters for these two, because the rate of TIMELY follows the RTT and the flows of both are timed by their ACKs. Both sides of the tables have ACKs behind data at switches, `ack=1` in margay's example. With ACKs first at switches too, which `ACKS_FIRST=1` does in ns-3 and is margay's default, flows up to 10 kB at 50% load have a mean slowdown with DCQCN of 1.33 in ns-3 and 1.35 to 1.36 in margay, where the tables have 1.57 and 1.63 to 1.66.

## Differences

- DCTCP is 1% to 2% slower in margay at every size. This is not traced.
- The 99th percentile of DCQCN's flows up to 100 kB is higher in margay at 50% load, 7.8 to 8.2 against 7.0, and lower at 30%, 4.9 to 5.0 against 5.5. A handful of flows decides it, and ns-3 has one seed.
- One flow of 2,297 in ns-3 and two in margay had not ended with DCQCN at 12 ms, when the runs stop. They are left out.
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
$ cargo run --release --example hpcc_2019 -- fat.txt flows load=50 >web50.txt
$ reproductions/hpcc-2019/ns-3.sh fat.txt web50.txt hpcc 12
$ cargo run --release --example hpcc_2019 -- fat.txt web50.txt hpcc until=12000
$ cargo run --release --example hpcc_2019 -- fat.txt web50.txt dcqcn until=12000 ack=1
```

`fat.txt` is `simulation/mix/fat.txt` of the HPCC repository. Both programs print a line for each flow: source, destination, size, start and FCT in nanoseconds, and the least FCT there can be.
