# EQDS

[EQDS](https://www.usenix.org/conference/nsdi22/presentation/olteanu) (Olteanu et al., NSDI 2022) keeps the queues of a datacenter in the sending hosts. A sender starts with a window of packets and then needs credit from the receiver. The receiver gives out credit at the speed of its link, in turns to all that have something for it. Packets are sprayed over all paths, and switches with short queues trim what does not fit. RCCC, the receiver-credit congestion control of Ultra Ethernet, follows this design. We run EQDS in margay and in htsim on the same flows. In a permutation the mean flow completion time (FCT) agrees within 0.3% and the 99th percentile within 0.8%. margay also reproduces the 2 simulations of the paper: the throughput of a permutation of 1,024 hosts, and the shares of 850 flows to one host.

## Comparison with htsim

Both simulate a fat tree of 128 hosts at 100 Gb/s with 1 µs per link. Packets have 4,150 bytes, queues hold 35 of them, the first window is 50 packets, and each sender sprays over 64 entropy values. These are htsim's defaults.

The reference is [csg-htsim](https://github.com/Broadcom/csg-htsim) at commit `841d9e7`, run as `htsim_eqds`. margay is `examples/eqds_2022.rs` with the preset [`csg-htsim-841d9e7`](../../src/model/presets/csg-htsim-841d9e7.md), and reads the same connection matrices. In margay EQDS is the RCCC of Ultra Ethernet with 3 other rules (`rccc::Config::eqds`). A sender whose packets were trimmed gets the credit to repeat them first. What a sender has not spent of its first window counts as credit it has. And a sender that asks for more credit has a turn even if it was given that much before.

FCT is in µs. Ranges are over 10 seeds.

| Flows | Simulator | Min | Median | 99th percentile | Max | Retransmissions |
| --- | --- | --- | --- | --- | --- | --- |
| Permutation, 128 of 2 MB | htsim | 169.9 to 170.3 | 198.0 to 200.5 | 206.9 to 212.0 | 207.0 to 213.1 | 1,015 to 1,495 |
| | margay | 169.9 to 170.2 | 195.9 to 199.7 | 205.3 to 210.8 | 206.1 to 211.1 | 1,078 to 1,477 |
| The same, queues of 8 packets | htsim | 170.0 to 170.6 | 201.4 to 203.1 | 211.8 to 218.1 | 213.1 to 218.7 | 4,712 to 5,166 |
| | margay | 170.1 to 170.4 | 201.7 to 203.3 | 211.7 to 217.4 | 212.7 to 220.3 | 4,548 to 5,154 |
| The same, a window of 25 packets | htsim | 170.0 to 170.3 | 208.1 to 210.1 | 217.1 to 221.4 | 217.7 to 221.6 | 356 to 540 |
| | margay | 170.1 to 170.4 | 207.7 to 210.5 | 218.6 to 227.3 | 219.1 to 227.6 | 284 to 498 |
| Incast, 127 of 2 MB | htsim | 20,772.4 to 20,793.0 | 20,813.9 to 20,833.2 | 20,961.7 to 20,963.1 | 20,961.9 to 20,963.3 | 5,893 to 5,942 |
| | margay | 20,763.7 to 20,783.3 | 20,836.2 to 20,859.3 | 20,964.5 to 20,968.4 | 20,965.1 to 20,968.5 | 5,844 to 5,908 |
| 3 hosts to 19, 21 of 2 MB | htsim | 210.0 | 1,633.0 to 1,633.1 | 1,637.9 to 1,638.2 | 1,637.9 to 1,638.2 | 0 |
| | margay | 209.9 to 210.5 | 1,633.0 to 1,633.1 | 1,637.9 to 1,638.2 | 1,637.9 to 1,638.2 | 0 |

In the last case hosts 1, 2 and 3 send to host 0, and hosts 2 and 3 to 9 others each. Hosts 2 and 3 can use a tenth of the link of host 0. The flow of host 1 gets the other 80% and completes after 210 µs. By the rules of RCCC (`eqds: false`) it takes 250 µs, because hosts 2 and 3 are first given a whole window each that they have no time to spend.

## The paper's simulations

Section 8 of the paper has 2 experiments in htsim. Its senders run TCP over EQDS. margay has no tunnel for TCP, so its flows use EQDS alone, with queues of 15 packets as in the paper and a first window of 30.

In Figure 8 each of 1,024 hosts sends to another over a fat tree of 10 Gb/s links. The table shows the mean throughput as a share of the link. margay's flows of NDP and EQDS have 20 MB. TCP and MPTCP send without end, and we measure them after 20 and 300 ms.

| | Paper | htsim | margay |
| --- | --- | --- | --- |
| TCP | 40% | not run | 39% |
| MPTCP, 8 subflows | close to 90% | not run | 89% |
| NDP | near-optimal | not run | 89% |
| EQDS | similar to NDP | 89% | 89% |

In Figure 14, 850 hosts send to one, whose link has 10 Gb/s. The fair share of the payload is 11.5 Mb/s. TCP is NewReno, measured from 2 s to 6 s. The flows of EQDS have 2 MB.

| | Paper | 1st percentile, Mb/s | Median | 99th percentile |
| --- | --- | --- | --- | --- |
| TCP, queue of 1,000 packets | many flows starve | 0 | 0 | 76.2 |
| TCP, 10,000 packets | in between | 0.1 | 11.6 | 21.1 |
| TCP, 100,000 packets | no flow starves | 9.9 | 11.3 | 15.2 |
| EQDS, 15 packets | equal shares | 11.4 | 11.4 | 11.5 |

## Differences

- With 850 senders the first windows overflow the queue of headers as well. 795 of htsim's flows then end between 1,281 and 1,320 ms, and the other 55, which get most of their credit after that, by 1,404 ms. In margay all end between 1,380 and 1,402 ms. The number of retransmissions differs by 0.1%.
- With a first window of 25 packets margay's senders repeat 365 packets on average, and htsim's 463. We have not traced why.
- A sender without credit asks for it again after an RTO in margay, and then waits twice as long each time. In htsim it asks only when a packet has timed out.
- htsim stops with a failed assertion when a flow shorter than its window loses a packet, so the tables have longer flows only.

## How to run

```console
$ reproductions/csg-htsim.sh htsim_eqds -nodes 128 -tm perm.cm -end 10000000 -seed 1
$ reproductions/csg-htsim.sh htsim_eqds -nodes 1024 -tm perm1024.cm -end 10000000 -linkspeed 10000 -q 15 -cwnd 30
$ cargo run --release --features mimalloc --example eqds_2022 -- 8 perm.cm seed=1
$ cargo run --release --features mimalloc --example eqds_2022 -- 16 perm1024.cm gbps=10 queue=15 window=30
$ cargo run --release --features mimalloc --example ndp_2017 -- 16 perm1024.cm gbps=10 queue=8 window=30
$ cargo run --release --features mimalloc --example mptcp_2011 -- permutation 16 perm1024.cm mbps=10000 subflows=1 from=20 until=60
$ cargo run --release --features mimalloc --example mptcp_2011 -- permutation 16 perm1024.cm mbps=10000 subflows=8 from=300 until=400
$ cargo run --release --features mimalloc --example mptcp_2011 -- permutation 16 incast850.cm mbps=10000 subflows=1 queue=1000 from=2000 until=6000 each=1
```

The first run of the script fetches csg-htsim and builds it in `target/`. Its patch leaves `htsim_eqds` as it is. The matrices of the last 2 rows of the first table, `incast_128.cm` and `outcast_incast.cm`, are in `target/csg-htsim/sim/datacenter/connection_matrices`, and so are the generators of the others: `python3 gen_permutation.py perm.cm 128 128 2000000 0 1`, `python3 gen_permutation.py perm1024.cm 1024 1024 20000000 0 1` and `python3 gen_incast.py incast850.cm 1024 850 2000000 0 1`.
