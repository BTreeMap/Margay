# CONGA, LetFlow and DRILL

This page compares 3 load balancing schemes for leaf-spine fabrics with ECMP. [CONGA](https://people.csail.mit.edu/alizadeh/papers/conga-sigcomm14.pdf) (Alizadeh et al., SIGCOMM 2014) sends each flowlet over the least congested path, as measured by the switches and fed back between leaves. [LetFlow](https://www.usenix.org/conference/nsdi17/technical-sessions/presentation/vanini) (Vanini et al., NSDI 2017) sends each flowlet over a random path. [DRILL](https://doi.org/10.1145/3098822.3098839) (Ghorbani et al., SIGCOMM 2017) picks a path for every packet from local queue lengths. We run them in margay and in the ns-3 of the Hermes authors on the same flows. The mean flow completion time (FCT) of ns-3 is in margay's range over 10 seeds in 11 of 14 cases, and at most 9% outside it in the other 3.

## Setup

The fabric connects 32 hosts through 4 leaf and 4 spine switches. All links are 10 Gb/s with 10 µs of delay, so the fabric is 2:1 oversubscribed. Hosts run DCTCP. Flow sizes follow the web search workload, and flows arrive as a Poisson process for 0.3 s at 40% or 70% of the capacity between leaves. The flowlet timeout is 500 µs. In the asymmetric case one leaf-spine link has 20% of the speed.

The reference is [ns3-load-balance](https://github.com/snowzjx/ns3-load-balance), the ns-3 of the authors of Hermes (SIGCOMM 2017), at commit `41a13506`. [ns-3.sh](ns-3.sh) applies [ns3-load-balance.patch](ns3-load-balance.patch) and runs it. margay is `examples/conga_2014.rs` with the preset [`ns3-load-balance-41a1350`](../../src/model/presets/ns3-load-balance-41a1350.md). The schemes are switch programs written from the papers (`src/model/program/`).

## Results

FCT is in ms, over the flows that completed in all runs. ns-3 has 1 run, and margay shows the range over 10 seeds.

| Links | Load | Scheme | Mean, ns-3 | margay | Mean up to 100 kB, ns-3 | margay | 99th percentile, ns-3 | margay |
| --- | --- | --- | --- | --- | --- | --- | --- | --- |
| Symmetric | 40% | ECMP | 4.29 | 4.21 to 4.54 | 0.48 | 0.45 to 0.49 | 50.6 | 45.4 to 55.4 |
| | | LetFlow | 4.24 | 4.21 to 4.67 | 0.46 | 0.45 to 0.50 | 45.2 | 45.9 to 57.2 |
| | | CONGA | 3.27 | 3.42 to 3.60 | 0.37 | 0.37 to 0.39 | 36.3 | 33.9 to 41.3 |
| | | DRILL | 5.77 | 5.72 to 5.88 | 0.34 | 0.31 to 0.32 | 80.7 | 70.7 to 76.8 |
| | 70% | ECMP | 9.25 | 8.53 to 10.17 | 0.73 | 0.73 to 0.77 | 97.8 | 88.6 to 134.4 |
| | | LetFlow | 8.82 | 8.68 to 9.75 | 0.72 | 0.73 to 0.79 | 97.6 | 96.2 to 116.5 |
| | | CONGA | 6.53 | 6.43 to 6.69 | 0.53 | 0.57 to 0.59 | 71.9 | 67.2 to 78.8 |
| | | DRILL | 10.79 | 9.76 to 9.85 | 0.44 | 0.37 to 0.38 | 136.0 | 121.6 to 125.7 |
| Asymmetric | 40% | ECMP | 10.53 | 9.37 to 18.01 | 0.94 | 0.83 to 1.02 | 238.7 | 207.9 to 476.3 |
| | | LetFlow | 5.78 | 5.30 to 5.99 | 0.60 | 0.63 to 0.68 | 61.2 | 54.0 to 78.2 |
| | | CONGA | 3.85 | 3.93 to 4.27 | 0.40 | 0.41 to 0.43 | 39.5 | 40.2 to 50.3 |
| | 70% | ECMP | 11.68 | 11.35 to 13.37 | 1.39 | 1.44 to 1.71 | 226.6 | 213.2 to 301.3 |
| | | LetFlow | 11.76 | 11.02 to 12.95 | 0.86 | 0.91 to 0.98 | 142.9 | 128.4 to 166.7 |
| | | CONGA | 9.83 | 9.54 to 10.05 | 0.70 | 0.75 to 0.82 | 121.8 | 104.7 to 125.7 |

Both simulators rank the schemes the same way. CONGA has the lowest mean in every case. On symmetric links it is 24% and 29% below ECMP in ns-3, and 20% and 28% in margay. LetFlow gains nothing there, and on asymmetric links at 40% load it is 45% below ECMP in ns-3 and 59% in margay. DRILL has the lowest FCT for flows up to 100 kB and the highest mean, because TCP takes reordering for loss. Its paper adds a reordering buffer below TCP at the receiver, which neither simulator has here.

## Behavior of the reference

margay follows 2 choices of ns3-load-balance in this comparison.

- Its receiver does not ACK a segment that arrives again: the call is commented out with "TODO Check". RFC 9293 asks for that ACK. With reordering this matters, because such an ACK counts as a duplicate and triggers further retransmissions. With it (`ack_duplicates: true`) the mean of DRILL at 40% load is 8.0 to 8.4 ms instead of 5.8.
- Its sender leaves the send loop after 2 segments, so an initial window of 10 acts like 2 (`max_burst: 2`).

The patch fixes a crash: CONGA erases map entries while it iterates over them, and reads one that may be missing.

## Differences

- DRILL remembers the best queue of its last decision. The reference keeps one per destination host, and margay one per destination leaf, as the paper does per set of next hops. At 70% load margay's mean is 7% to 9% lower on 3 sets of flows. With one per host it is 2% to 3% lower.
- For flows up to 100 kB the mean is 6% to 16% lower under DRILL in margay. This is not traced.
- For the same flows the mean is 7% to 17% higher under CONGA in margay at 70% load. The reference counts a packet as load when it is queued, and margay when it is sent, as the CONGA paper has it. In a copy of margay that counts at the queue the mean is 1% to 5% higher.
- ECMP on asymmetric links depends most on the seed, because a few long flows that hash to the slow link dominate the mean. Up to 13 of 1,384 flows had not completed after 0.8 s at 40% load in margay, and 28 to 65 of 2,462 at 70% load, where ns-3 has 43.
- The testbed results of the CONGA paper use CUBIC and are not compared. Its finding that a failed link hurts ECMP far more than CONGA holds here.

## How to run

```console
$ reproductions/conga-2014/ns-3.sh Conga 0.4 >flows.txt
$ cargo run --release --features mimalloc --example conga_2014 -- flows.txt lb=conga until=800 seed=1
$ reproductions/conga-2014/ns-3.sh Conga 0.4 true >flows-slow.txt
$ cargo run --release --features mimalloc --example conga_2014 -- flows-slow.txt lb=conga until=800 seed=1
```
