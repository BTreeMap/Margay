# CONGA, LetFlow and DRILL

This page compares 3 load balancing schemes for leaf-spine fabrics with ECMP. [CONGA](https://people.csail.mit.edu/alizadeh/papers/conga-sigcomm14.pdf) (Alizadeh et al., SIGCOMM 2014) sends each flowlet over the least congested path, as measured by the switches and fed back between leaves. [LetFlow](https://www.usenix.org/conference/nsdi17/technical-sessions/presentation/vanini) (Vanini et al., NSDI 2017) sends each flowlet over a random path. [DRILL](https://doi.org/10.1145/3098822.3098839) (Ghorbani et al., SIGCOMM 2017) picks a path for every packet from local queue lengths. We run them in margay and in the ns-3 of the Hermes authors on the same flows. The mean flow completion time (FCT) of ns-3 is in margay's range over 10 seeds in 10 of 14 cases, and at most 5.3% outside it in the other 4.

## Setup

The fabric connects 32 hosts through 4 leaf and 4 spine switches. All links are 10 Gb/s with 10 µs of delay, so the fabric is 2:1 oversubscribed. Hosts run DCTCP. Flow sizes follow the web search workload, and flows arrive as a Poisson process for 0.3 s at 40% or 70% of the capacity between leaves. The flowlet timeout is 500 µs. In the asymmetric case one leaf-spine link has 20% of the speed.

The reference is [ns3-load-balance](https://github.com/snowzjx/ns3-load-balance), the ns-3 of the authors of Hermes (SIGCOMM 2017), at commit `41a13506`. [ns-3.sh](ns-3.sh) applies [ns3-load-balance.patch](ns3-load-balance.patch) and runs it. margay is `examples/conga_2014.rs` with the preset [`ns3-load-balance-41a1350`](../../src/model/presets/ns3-load-balance-41a1350.md). The schemes are switch programs written from the papers (`src/model/program/`).

## Results

FCT is in ms, over the flows that completed in all runs. ns-3 has 1 run, and margay shows the range over 10 seeds.

| Links | Load | Scheme | Mean, ns-3 | margay | Mean up to 100 kB, ns-3 | margay | 99th percentile, ns-3 | margay |
| --- | --- | --- | --- | --- | --- | --- | --- | --- |
| Symmetric | 40% | ECMP | 4.29 | 4.20 to 4.56 | 0.48 | 0.46 to 0.49 | 50.6 | 45.2 to 54.9 |
| | | LetFlow | 4.24 | 4.17 to 4.74 | 0.46 | 0.45 to 0.50 | 45.2 | 42.7 to 56.2 |
| | | CONGA | 3.27 | 3.39 to 3.55 | 0.37 | 0.36 to 0.38 | 36.3 | 34.7 to 41.1 |
| | | DRILL | 5.77 | 5.98 to 6.07 | 0.34 | 0.31 | 80.7 | 74.4 to 80.0 |
| | 70% | ECMP | 9.25 | 8.54 to 10.19 | 0.73 | 0.73 to 0.78 | 97.8 | 93.6 to 129.2 |
| | | LetFlow | 8.82 | 8.01 to 10.22 | 0.72 | 0.73 to 0.79 | 97.6 | 82.7 to 134.8 |
| | | CONGA | 6.53 | 6.37 to 6.69 | 0.53 | 0.56 to 0.60 | 71.9 | 69.5 to 81.3 |
| | | DRILL | 10.79 | 10.08 to 10.22 | 0.44 | 0.37 | 136.0 | 124.7 to 128.4 |
| Asymmetric | 40% | ECMP | 10.53 | 8.91 to 18.05 | 0.94 | 0.80 to 1.05 | 238.7 | 183.7 to 499.4 |
| | | LetFlow | 5.78 | 5.25 to 6.28 | 0.60 | 0.61 to 0.69 | 61.2 | 53.6 to 77.0 |
| | | CONGA | 3.85 | 3.95 to 4.29 | 0.40 | 0.40 to 0.43 | 39.5 | 38.9 to 48.5 |
| | 70% | ECMP | 11.72 | 11.64 to 13.58 | 1.39 | 1.40 to 1.69 | 226.6 | 219.6 to 328.1 |
| | | LetFlow | 11.76 | 11.76 to 12.52 | 0.86 | 0.91 to 0.99 | 142.9 | 130.2 to 158.1 |
| | | CONGA | 9.83 | 9.61 to 9.96 | 0.70 | 0.76 to 0.81 | 121.8 | 106.3 to 132.7 |

Both simulators rank the schemes the same way. CONGA has the lowest mean in every case. On symmetric links it is 24% and 29% below ECMP in ns-3, and 21% and 28% in margay. LetFlow gains nothing there, and on asymmetric links at 40% load it is 45% below ECMP in ns-3 and 58% in margay. DRILL has the lowest FCT for flows up to 100 kB and the highest mean, because TCP takes reordering for loss. Its paper adds a reordering buffer below TCP at the receiver, which neither simulator has here.

## Behavior of the reference

margay follows 2 choices of ns3-load-balance in this comparison.

- Its receiver does not ACK a segment that arrives again: the call is commented out with "TODO Check". RFC 9293 asks for that ACK. With reordering this matters, because such an ACK counts as a duplicate and triggers further retransmissions. With it (`ack_duplicates: true`) the mean of DRILL at 40% load is 6.5 ms instead of 6.0.
- Its sender leaves the send loop after 2 segments, so an initial window of 10 acts like 2 (`max_burst: 2`).

The patch fixes a crash: CONGA erases map entries while it iterates over them, and reads one that may be missing.

## Differences

- DRILL remembers the best queue of its last decision. The reference keeps one per destination host, and margay one per destination leaf, as the paper does per set of next hops. At 70% load margay's mean is 4% to 7% lower on 3 sets of flows. With one per host it is within 1.2%.
- For flows up to 100 kB the mean under DRILL is 9% to 10% lower in margay at 40% load and 13% to 17% lower at 70%. This is not traced.
- For the same flows the mean under CONGA is 6% to 15% higher in margay at 70% load. The reference counts a packet as load when it is queued, and the load it reports has no upper limit. margay counts a packet when it is sent and reports the load in 3 bits, as the CONGA paper has it. In a copy of margay that does what the reference does, the mean is 3% to 10% higher. The rest is not traced.
- ECMP on asymmetric links depends most on the seed, because a few long flows that hash to the slow link dominate the mean. Up to 13 of 1,384 flows had not completed after 0.8 s at 40% load in margay, and 28 to 65 of 2,462 at 70% load, where ns-3 has 43.
- The testbed results of the CONGA paper use CUBIC and are not compared. Its finding that a failed link hurts ECMP far more than CONGA holds here.

## How to run

```console
$ reproductions/conga-2014/ns-3.sh Conga 0.4 >flows.txt
$ cargo run --release --features mimalloc --example conga_2014 -- flows.txt lb=conga until=800 seed=1
$ reproductions/conga-2014/ns-3.sh Conga 0.4 true >flows-slow.txt
$ cargo run --release --features mimalloc --example conga_2014 -- flows-slow.txt lb=conga until=800 seed=1
```
