# NDP

[NDP](https://doi.org/10.1145/3098822.3098825) (Handley et al., SIGCOMM 2017) trims a packet to its header when a queue is full, sprays packets over all paths, and lets the receiver pace the sender with PULL packets. Its authors evaluated it in htsim. We run the same flows in margay and in htsim. The median, 99th percentile and maximum flow completion time (FCT) agree within 0.5%, and the number of retransmissions within 2%.

## Setup

Both simulate a fat tree of 432 hosts with 9,000-byte packets, 64-byte headers and 1 µs per link. The traffic comes from htsim's generators: a permutation, and incasts to host 0. We use 2 settings: htsim's defaults (100 Gb/s, queues and an initial window of 15 packets) and the paper's (10 Gb/s, queues of 8 packets, an initial window of 30).

htsim is [csg-htsim](https://github.com/Broadcom/csg-htsim) at commit `841d9e7`, run as `htsim_ndp -strat perm`. margay is `examples/ndp_2017.rs` with a model written from htsim's `ndp.cpp`, and reads the same connection matrices. With htsim's defaults each simulator ran with 3 seeds, with the paper's setting with 2. Ranges are over seeds.

## htsim's defaults

FCT is in µs.

| Flows | Simulator | Min | Median | 99th percentile | Max | Retransmissions |
| --- | --- | --- | --- | --- | --- | --- |
| Permutation, 432 of 2 MB | htsim | 167.2 to 167.5 | 304.1 to 304.4 | 308.0 to 308.7 | 309.3 to 310.1 | 0 |
| | margay | 167.2 to 167.3 | 303.9 to 304.2 | 307.7 to 308.6 | 308.0 to 311.1 | 0 |
| Incast, 100 of 135 kB | htsim | 272.6 to 410.4 | 1,070.3 | 1,106.2 | 1,106.2 | 1,476 |
| | margay | 95.7 to 234.2 | 1,069.2 to 1,070.0 | 1,107.7 to 1,109.9 | 1,107.7 to 1,109.9 | 1,478 |
| Incast, 431 of 135 kB | htsim | 2,531.8 to 3,057.7 | 4,611.1 to 4,611.7 | 4,766.2 | 4,769.2 | 6,477 |
| | margay | 2,852.7 to 3,172.0 | 4,610.2 to 4,611.0 | 4,767.4 to 4,767.7 | 4,770.3 to 4,770.6 | 6,479 |
| Incast, 431 of 900 kB | htsim | 29,348.8 to 29,904.1 | 31,444.0 to 31,444.8 | 31,599.2 to 31,599.3 | 31,602.1 to 31,602.3 | 6,477 |
| | margay | 29,685.8 to 30,005.1 | 31,443.3 to 31,444.0 | 31,600.5 to 31,600.8 | 31,603.4 to 31,603.7 | 6,479 |

The max FCT of an incast is 1.1 to 3.7 µs higher in margay. We think this comes mostly from its 2 additional retransmissions, since a packet takes 725 ns on a link. The min FCT depends on which packets of the first window survive, and 3 seeds are too few to compare it.

## The paper's setting

Section 6.1 of the paper gives 2 numbers for this network. In a permutation NDP achieves 92% utilization, and the slowest flow gets 9 Gb/s. An incast of 450 kB responses completes within 1% of the optimum. The table shows the same metrics for a permutation of 432 flows of 20 MB and a 100:1 incast of 450 kB, whose optimum is 36,256 µs.

| Metric | Paper | htsim | margay |
| --- | --- | --- | --- |
| Permutation: mean throughput, Gb/s | 9.2 | 9.17 | 9.18 |
| Permutation: slowest flow, Gb/s | 9 | 8.94 | 8.93 to 8.98 |
| Permutation: retransmissions | not given | 58,848 to 59,054 | 58,192 to 58,377 |
| Incast: max FCT above the optimum | 1% | 1.37% to 1.39% | 1.39% to 1.41% |
| Incast: retransmissions | not given | 3,008 to 3,009 | 3,009 to 3,010 |

The paper does not give the flow size of its permutation, and we chose 20 MB.

## Differences

- In the permutation at 10 Gb/s htsim has 58,848 to 59,054 retransmissions, about 1% more than margay. This is not traced. The simulators differ in 2 rules: htsim gives NACKs a lower priority than ACKs, where margay gives both the same, and htsim serves headers before data by weighted round robin (100,000:1), where margay uses strict priority.
- With 431 senders in the paper's setting no flow completes in either simulator. The first windows overflow the header queue, and a packet that loses its header is never retransmitted. The paper returns such headers to the sender. margay does not model this, and this version of htsim has its retransmission timer switched off.
- A port in margay counts the packet on the wire against its queue limit, as htsim does. Without that rule margay trims 33% fewer packets with queues of 8 packets.

## How to run

```console
$ reproductions/csg-htsim.sh htsim_ndp -nodes 432 -tm perm.cm -strat perm -end 200000 -seed 13
$ reproductions/csg-htsim.sh htsim_ndp -nodes 432 -tm perm.cm -strat perm -end 5000000 -linkspeed 10000 -q 8 -cwnd 30
$ cargo run --release --features mimalloc --example ndp_2017 -- 12 perm.cm seed=1
$ cargo run --release --features mimalloc --example ndp_2017 -- 12 perm.cm seed=1 gbps=10 queue=8 window=30
```

Both print one line per flow with the time of its last ACK in µs. The first run of the script fetches csg-htsim and builds it in `target/`. Its patch leaves `htsim_ndp` as it is. The generators are in `target/csg-htsim/sim/datacenter/connection_matrices`: `python3 gen_permutation.py perm.cm 432 432 2000000 0 1` and `python3 gen_incast.py incast.cm 432 431 135000 0 1`.
