# Reproductions

Each section takes a published result, runs its scenario on margay, and gives margay's numbers beside the published ones and beside a new run of the original simulator where it still builds. [roadmap.md](roadmap.md) sets the bar at 30 to 50 papers. Seven are here, and the last section lists the next.

The table gives each result, what margay gets, and what it was compared with.

| Result | margay | Compared with |
| --- | --- | --- |
| [Ultra Ethernet](#ultra-ethernet) with NSCC: flow completion times | ranges over four seeds overlap in twelve cases, in a third to a fifth of the run time | uet-htsim on the same flows |
| [MRC](#mrc) with failed ports, switches and paths | the same share of throughput lost for each, and none for failures between switches | the measurements in the paper |
| [NDP](#ndp) flow completion times | within 0.5%, in a seventh to a quarter of the wall-clock time | htsim on the same flows |
| [DCTCP](#dctcp) queue length at 2 to 40 flows | peak within 1 packet of the paper's analysis, within 3 of ns-3 | the analysis, and ns-3.49, which runs 45 to 56 times longer |
| DCTCP throughput over two bottlenecks | within 2.6% with a minimum cwnd of 2 segments | the testbed figures in the paper |
| TCP throughput against loss rate, [Mathis et al.](#the-square-root-law) | 1.3% to 2.3% below the paper's constants at a loss rate of 1 in 10,000 | the constants the paper derives |
| [CUBIC](#cubic)'s average window against loss rate | follows the window function of RFC 9438 from loss to loss within 2%; as Reno, within 4% of margay's Reno | the function and the tables of RFC 9438 |
| Link utilization with small buffers, [Appenzeller et al.](#buffer-sizing) | within 0.6 points in all 16 rows of the paper's table | the paper's table and ns-2.35 |

## Ultra Ethernet

[Ultra Ethernet](https://ultraethernet.org/) 1.1 sprays the packets of a connection over many paths and holds one window for all of them: its congestion control, NSCC, reads ECN marks and delay. The reference is [uet-htsim](https://github.com/ultraethernet/uet-htsim), the simulator of the consortium. On the same flows the median and the last flow completion time (FCT) have ranges over four seeds that overlap in all twelve cases below, and margay takes a third to a fifth of the time.

### What was run

margay is `examples/ue_1_1.rs`. The transport, `src/model/uet.rs`, is written from the text of the standard and runs with uet-htsim's numbers, the preset `uet-htsim-65ea315`. uet-htsim is commit `65ea315`, run as `htsim_uec -sender_cc_only`. Both read the connection matrices that come with uet-htsim.

The network is a fat tree at 100 Gb/s with 1 µs a link. Packets are 4,150 bytes, and a flow has 64 entropy values. Switches mark from 0.2 to 0.8 of a BDP and trim at one. Where they drop instead, a queue holds five.

### Results

The table gives FCT in microseconds and the number of packets sent again, each as its range over four seeds. Every flow is 2 MB. The scheme that picks entropy values is uet-htsim's default, which uses those of unmarked ACKs again, unless the row names another.

| Flows | Simulator | Median FCT | Last FCT | Sent again |
| --- | --- | --- | --- | --- |
| One | uet-htsim | 176.2 | 176.2 | 0 |
| | margay | 176.2 | 176.2 | 0 |
| 2 to 1 | uet-htsim | 328.9 to 338.5 | 338.9 to 341.7 | 43 to 44 |
| | margay | 333.4 to 338.5 | 338.9 to 341.3 | 43 to 44 |
| 15 to 1 | uet-htsim | 2,159 to 2,324 | 2,461 to 2,503 | 780 to 806 |
| | margay | 2,147 to 2,339 | 2,455 to 2,478 | 824 to 827 |
| 127 to 1 | uet-htsim | 20,703 to 20,811 | 21,031 to 21,048 | 72,383 to 72,970 |
| | margay | 20,770 to 20,797 | 21,028 to 21,040 | 72,834 to 73,208 |
| Permutation of 16 hosts | uet-htsim | 191.0 to 192.4 | 194.4 to 199.2 | 0 |
| | margay | 189.0 to 191.8 | 192.6 to 199.2 | 0 |
| Permutation of 128 | uet-htsim | 193.7 to 194.3 | 201.7 to 205.6 | 0 to 5 |
| | margay | 193.7 to 194.5 | 202.9 to 207.2 | 0 to 4 |
| Permutation of 1,024 | uet-htsim | 195.8 to 196.1 | 204.0 to 208.2 | 3 to 13 |
| | margay | 195.6 to 196.1 | 205.8 to 208.5 | 0 to 13 |
| Permutation of 128, oblivious | uet-htsim | 201.5 to 204.4 | 239.4 to 250.9 | 120 to 342 |
| | margay | 201.8 to 204.9 | 229.3 to 255.6 | 210 to 298 |
| Permutation of 128, bitmap | uet-htsim | 193.8 to 195.0 | 203.9 to 207.1 | 0 to 12 |
| | margay | 193.4 to 194.7 | 202.8 to 210.4 | 0 to 12 |
| Permutation of 128, switches drop | uet-htsim | 193.7 to 194.3 | 203.2 to 206.4 | 0 |
| | margay | 193.7 to 194.1 | 202.9 to 207.2 | 0 |
| 15 to 1, switches drop | uet-htsim | 2,297 to 2,374 | 2,704 to 2,746 | 417 to 435 |
| | margay | 2,334 to 2,443 | 2,744 to 2,760 | 424 to 434 |
| The same, losses found early | uet-htsim | 2,049 to 2,149 | 2,448 to 2,469 | 431 to 450 |
| | margay | 1,954 to 2,184 | 2,468 to 2,477 | 424 to 435 |

In the last row uet-htsim runs with `-sleek`, which counts the packets that arrived out of order, and margay with a reordering window of 18 µs, one and a half base RTTs.

### Differences

- The standard and its simulator differ in one rule that matters here. An ACK for a packet that was sent again more than once has no valid RTT. The standard then leaves the window as it is (Section 3.6.13.5), and uet-htsim goes on with the average delay. The table has uet-htsim's rule on both sides. With the standard's, margay sends 5% more packets again in the incast of 127, 76,099 and 76,169 with two seeds.
- margay sends 2% to 6% more packets again in the incast of 15. This is not traced.
- In one run of four of the incast of 127 a packet waited for its RTO. We traced such a packet in another incast. NACKs had cut the window to one packet after it left, so nothing more could leave. It had not asked for an ACK, and too few bytes had arrived to cause one. The standard has no rule for this case.
- Three rules in which margay differs on purpose are in the notes of the preset ([uet-htsim-65ea315](../src/model/presets/uet-htsim-65ea315.md)).
- Not compared: receiver credit (RCCC), which margay does not have, and several planes, which this commit of uet-htsim refuses.

### Time taken

The table shows wall time for the whole program on the machine of [performance.md](performance.md), one thread each, the best of three runs.

| Flows | uet-htsim | margay | Ratio |
| --- | --- | --- | --- |
| Permutation of 1,024 | 9,493 ms | 1,940 ms | 4.9 |
| 127 to 1 | 691 ms | 218 ms | 3.2 |

### To run it again

```console
$ htsim_uec -tm connection_matrices/incast.cm -sender_cc_only -end 30000 -seed 1
$ cargo run --release --example ue_1_1 -- 4 incast.cm seed=1
$ cargo run --release --example ue_1_1 -- 8 perm_128n_128c_2MB.cm seed=1 spraying=oblivious
$ cargo run --release --example ue_1_1 -- 4 incast.cm seed=1 trim=0 reordering=18
```

The first argument is the number of ports of a switch: 4, 8 and 16 give 16, 128 and 1,024 hosts.

## MRC

[MRC](https://arxiv.org/abs/2605.04333) (Araujo et al., 2026) connects each NIC to four or eight parallel fabrics, sprays every connection over all of them by source routing, and leaves a path as soon as it loses a packet. Its paper measures what failures leave of a transfer. margay loses the same share for every failed port and switch, and nothing for failures between switches. With three timers fitted, it also follows the paper's all-reduce under packet loss.

### What was run

margay is `examples/mrc_2026.rs`, on the Ultra Ethernet transport with what MRC adds: entropy values that are paths, retired on a loss and probed before they return, and ACKs that say which ports of a host are down. The paper gives no table of parameters. The preset [mrc-2026](../src/model/presets/mrc-2026.md) says where each number is from. The header is 138 bytes, and the delays are set so that the two latencies the paper measures hold.

Two hosts of eight ports at 100 Gb/s send to each other without end. What the paper does over seconds is done here over tenths of milliseconds, about seven RTTs each, because a sender reacts within a few RTTs.

### Failures

The table gives each experiment, what the paper reports, and margay's payload throughput in Gb/s. The paper's bandwidths of incast flows are read from the drawing commands of its PDF.

| Experiment | Paper | margay |
| --- | --- | --- |
| No failure (Section 5.2.1) | about 770 | 770.3 by the header, 763 with the ACKs of the other direction |
| Four of eight ports fail, one at a time (Figure 9a) | falls with each | 763, 668, 572, 477, 382 |
| Four ports fail at once (Figure 9b) | about half, and recovers | 382, then 763 |
| The T0 switch of one plane fails (Figure 10) | about 100 less | 95 less |
| 20 links between T0s and T1s fail in turn (Figure 9c) | minimal impact | never below 759 |
| A T1 switch fails (Figure 11) | no steady loss | never below 761 |
| One of two paths on a plane drops 20% (Figures 12 and 13) | replaced at once, line rate kept | replaced at once, 762 to 764 from 0.1 ms on |
| Seven hosts send to one, and an eighth to its neighbour (Figure 18c) | 55.7 for each of the seven, 389 for the eighth | 52 to 57, and 385 |

Each lost port costs 95.4 Gb/s, which is its payload rate less the ACKs. In the last row the paper's testbed has no source routing, so its packets are 40 bytes shorter: 4,096 of 4,214 bytes on the wire is 389 Gb/s of 400, and 4,096 of 4,254 is 385. The seven flows get 378 together, because the headers of trimmed packets take the rest.

### Loss

Figure 16 of the paper is a ring all-reduce over 64 hosts of four ports at 100 Gb/s, whose NICs drop packets at random. The table gives its throughput in Gb/s by message size, with the paper's curves read from the PDF.

| Message | No loss: paper | margay | 0.1%: paper | margay | 1%: paper | margay |
| --- | --- | --- | --- | --- | --- | --- |
| 4 MB | 43 | 34 | 12 | 12 | 6 | 5 |
| 16 MB | 104 | 106 | 31 | 28 | 17 | 12 |
| 64 MB | 183 | 228 | 81 | 78 | 45 | 39 |
| 256 MB | 272 | 325 | 131 | 192 | 75 | 113 |
| 1 GB | 378 | 365 | 220 | 307 | 106 | 154 |
| 4 GB | 381 | not run | 339 | not run | 146 | not run |

Three timers that the paper leaves open are fitted to these curves: an RTO of 144 µs, a reordering window of 7.2 µs, and a probe of each retired path every 0.58 ms. The table therefore shows that one set of timers explains both loss rates. It is no prediction.

What sets the level at 1% is the rule that only a path without a loss carries data. A retired path returns after three probes, and at 1% losses come about as fast as paths return. During the 1 GB run the median host has 195 to 230 of its 256 paths retired, and in 29 of 30 samples some host has none left. With probes four times as often the same run gives 253 Gb/s. At 0.1% the median is about 30 paths.

margay's ring starts a step when the one before it has ended. We think NCCL overlaps them, which would explain why the paper is ahead at 1 GB without loss.

### A SACK that says things once

The standard gives an example of how a receiver picks the 64 packets its next SACK covers (Section 3.5.12.4.3): from the lowest new arrival up, each once. margay had this rule first. In the experiment of Figure 12 the dropping path also drops ACKs, and what a lost ACK had said was not said again. The sender took arrived packets for lost and retired good paths, and throughput fell to between 415 and 560 Gb/s for half a millisecond. margay's receiver now goes round the packets it holds out of order, so a lost ACK costs one round, and the loss of throughput is gone.

### Differences

- The paper's NICs take seconds to move all connections off a failed port, and margay's sender takes an RTT. Only the steady state is compared.
- The delay of a NIC, 2.2 µs at each end, is part of the delay of its links.
- Not run: the comparison with RoCE, which needs DCQCN and PFC, and the all-to-all of Figure 17.

### To run it again

```console
$ cargo run --release --example mrc_2026 -- ports
$ cargo run --release --example mrc_2026 -- incast steps=1000
$ cargo run --release --example mrc_2026 -- ring megabytes=64 permille=10
```

The other experiments are `cables`, `t0`, `t1` and `path`.

## NDP

[NDP](https://doi.org/10.1145/3098822.3098825) (Handley et al., SIGCOMM 2017) cuts a packet to its header when a queue is full, sends every packet of a flow on a different path, and lets the receiver pace the sender with pulls. Its authors evaluated it in htsim. On the same flows margay and htsim agree to 0.5% on the median, the 99th percentile and the last completion time, and to 3% on the number of packets sent again. margay takes a seventh to a quarter of the time.

### What was run

htsim is [csg-htsim](https://github.com/Broadcom/csg-htsim) at commit `841d9e7`, built with its Makefile, run as `htsim_ndp -strat perm`. margay is `examples/ndp_2017.rs`, which reads htsim's connection matrices and prints the same lines. The model is `src/model/ndp.rs`, written from htsim's `ndp.cpp`.

Both simulate a fat tree of 432 hosts with 9,000-byte packets, 64-byte headers and 1 µs per link. The flows come from htsim's generators: a permutation, in which every host sends to one other host, and incasts, in which many hosts send to host 0 at the same instant. Two settings are used. The first is htsim's defaults: 100 Gb/s, queues of 15 packets, a first window of 15 packets. The second is the paper's: 10 Gb/s and queues of 8 packets, with a first window of 30 packets.

htsim ran with seeds 13, 1 and 2 and margay with seeds 1, 2 and 3 in the first setting, and with two seeds each in the second. A range in a table is the range over seeds.

### htsim's defaults

The table shows when flows were acknowledged in full, in microseconds from their start, and how many packets were sent a second time.

| Flows | Simulator | First | Median | 99th percentile | Last | Sent again |
| --- | --- | --- | --- | --- | --- | --- |
| Permutation, 432 of 2 MB | htsim | 167.2 to 167.5 | 304.1 to 304.4 | 308.0 to 308.7 | 309.3 to 310.1 | 0 |
| | margay | 167.2 | 304.5 to 304.7 | 308.4 to 309.4 | 309.0 to 310.2 | 0 |
| Incast, 100 of 135 kB | htsim | 272.6 to 410.4 | 1,070.3 | 1,106.2 | 1,106.2 | 1,476 |
| | margay | 231.3 to 240.0 | 1,070.3 to 1,071.8 | 1,107.7 to 1,109.9 | 1,107.7 to 1,109.9 | 1,478 |
| Incast, 431 of 135 kB | htsim | 2,531.8 to 3,057.7 | 4,611.1 to 4,611.7 | 4,766.2 | 4,769.2 | 6,477 |
| | margay | 2,542.1 to 2,854.9 | 4,610.2 to 4,611.0 | 4,765.5 to 4,767.4 | 4,770.3 to 4,770.4 | 6,479 |
| Incast, 431 of 900 kB | htsim | 29,348.8 to 29,904.1 | 31,444.0 to 31,444.8 | 31,599.2 to 31,599.3 | 31,602.1 to 31,602.3 | 6,477 |
| | margay | 29,375.2 to 29,688.0 | 31,443.3 to 31,444.0 | 31,598.5 to 31,600.5 | 31,603.4 to 31,603.5 | 6,479 |

The last flow of an incast ends 1.1 to 3.7 µs later in margay than in htsim. A packet takes 725 ns on a link, and margay sends two packets more a second time, so we think the two extra packets are most of that. The first flow of the 100-sender incast ends earlier in margay than in any of the three htsim runs. Which flow is first depends on which packets of the first window survive, and three seeds do not say whether the two simulators differ there.

### The paper's setting

The paper reports two numbers for this network (its section 6.1). In a permutation NDP uses 92% of the network and its slowest flow gets 9 Gb/s of 10. An incast of 450 kB responses completes 1% later than the best possible.

The table shows the same quantities from both simulators: 432 flows of 20 MB in a permutation, and 100 senders of 450 kB in an incast, whose best possible time is 36,256 µs on one 10 Gb/s link.

| Quantity | Paper | htsim | margay |
| --- | --- | --- | --- |
| Permutation: mean throughput, Gb/s | 9.2 | 9.17 | 9.18 to 9.19 |
| Permutation: slowest flow, Gb/s | 9 | 8.94 | 8.90 to 8.93 |
| Permutation: packets sent again | not given | 58,848 to 59,054 | 57,441 to 57,623 |
| Incast: last flow over the best possible | 1% | 1.37% to 1.39% | 1.41% |
| Incast: packets sent again | not given | 3,008 to 3,009 | 3,010 |

The paper's section 6.2 gives a first window of 30 packets for most of its simulations. We found no flow size for its permutation, so the 20 MB is our choice.

### Differences

Three differences remain, and their causes are not all known.

- margay sends 2% to 3% fewer packets again in the permutation at 10 Gb/s, and its slowest flow is up to 0.04 Gb/s slower. We have not traced this. Two places where the models differ are candidates: htsim gives negative acknowledgements a lower priority than acknowledgements where margay gives both the same, and htsim serves headers before data by a weighted round robin of 100,000 to 1 where margay always serves them first.
- The random numbers differ, and so does the order of events that fall in the same picosecond. Per-flow times therefore differ, and only statistics over flows are compared.
- With 431 senders in the paper's setting no flow completes in either simulator. The first windows overflow the queue of headers, and a packet whose header is lost is never sent again. The paper recovers such packets by returning headers to the sender, which margay does not model, and htsim's retransmission timer is switched off in this version.

One difference was found by this comparison and removed. A port in margay did not count the packet on the wire against the limit of its queue, and htsim does. With queues of 8 packets margay then trimmed a third fewer packets than htsim. A port now counts that packet until its last bit has left.

### Time taken

The table shows wall time for the whole program, start to exit, on the machine of [performance.md](performance.md): the best of three runs, or one run for the last row. htsim is built by its Makefile with `-O2`, margay with `cargo build --release`.

| Flows | htsim | margay | Ratio |
| --- | --- | --- | --- |
| Permutation, 432 of 2 MB | 1,316 ms | 345 ms | 3.8 |
| Incast, 431 of 135 kB | 230 ms | 34 ms | 6.8 |
| Incast, 431 of 900 kB | 603 ms | 107 ms | 5.6 |
| Permutation, 432 of 20 MB | 14,194 ms | 3,112 ms | 4.6 |

Both use one thread: margay runs on its sequential executor here. The last row is 20.8 million events in margay, 150 ns each.

### To run it again

```console
$ git clone https://github.com/Broadcom/csg-htsim && cd csg-htsim/sim
$ make
$ cd datacenter
$ python3 connection_matrices/gen_permutation.py perm.cm 432 432 2000000 0 1
$ python3 connection_matrices/gen_incast.py incast.cm 432 431 135000 0 1
$ ./htsim_ndp -nodes 432 -tm perm.cm -strat perm -end 200000 -seed 13
$ ./htsim_ndp -nodes 432 -tm perm.cm -strat perm -end 5000000 -linkspeed 10000 -q 8 -cwnd 30
```

```console
$ cargo run --release --example ndp_2017 -- 12 perm.cm seed=1
$ cargo run --release --example ndp_2017 -- 12 perm.cm seed=1 gbps=10 queue=8 window=30
```

Both print one line per flow with the time its last acknowledgement arrived, in microseconds. With `threads=2` margay runs in partitions on two threads and prints the same lines.

## DCTCP

[DCTCP](https://doi.org/10.1145/1851275.1851192) (Alizadeh et al., SIGCOMM 2010) has switches mark packets when a queue is longer than a threshold, and senders shrink their windows by half the share of packets marked. Section 3.3 of the paper predicts the queue of N long flows by analysis and checks the prediction in ns-2 (Figure 12). margay's queue agrees with the analysis to one packet on the maximum for 2, 10 and 40 flows. For 2 and 10 flows its swing is within 2 packets and its period within 4.1%. On the paper's testbed with two bottlenecks margay gives each group of senders the measured throughput to within 2.6%, with one exception that ns-3 shares and that the section on it traces to the least window a sender keeps. ns-3.49 on the scenario of the analysis is compared with margay under ns-3's own rules, which the preset `ns-3.49` holds. With 10 flows the two are at most one packet apart on the maximum, two on the swing and 0.4% on the period. With 2 and 40 flows their periods are 2% apart when a window is cut at once, and 7% to 8% apart as ns-3 ships. One simulated second takes ns-3 45 to 56 times as long as margay.

### What was run

margay is `examples/dctcp_2010.rs`. The model is `src/model/tcp.rs`: NewReno with DCTCP's use of marks, written from RFC 5681, RFC 6582, RFC 6298 and the paper. Every sender below is a preset.

The scenario is the paper's. N senders and one receiver attach to one switch on links of 10 Gb/s. The cables are cut so that a packet and its acknowledgement take 100 µs with nothing queued. Packets are 1,500 bytes. The switch marks a packet that finds more than K = 40 packets in the queue toward the receiver, and the gain is 1/16. Flows start 7 µs apart and never end. The queue is read once for every packet the link can carry, from 50 ms to 150 ms.

The analysis gives three numbers, with C × RTT the 83.3 packets a round trip carries: the queue peaks at K + N packets, it swings by ½√(2N(C × RTT + K)) packets, and it repeats every ½√(2(C × RTT + K)/N) round trips.

### Results

The table gives each number from the analysis and from margay. The swing in margay is from the 1st to the 99th percentile of the queue. The period is the time between two cuts of one flow, in round trips of 100 µs plus the mean time a packet spends in the queue.

| Flows | Most queued: analysis | margay | Swing: analysis | margay | Period: analysis | margay |
| --- | --- | --- | --- | --- | --- | --- |
| 2 | 42 | 43 | 11.1 | 10 | 5.55 | 5.32 |
| 10 | 50 | 51 | 24.8 | 23 | 2.48 | 2.49 |
| 40 | 80 | 81 | 49.7 | 43 | 1.24 | 1.44 |

No packet is dropped in any of the three, and the queue never empties, so the link stays full.

The paper says of its ns-2 runs that the analysis predicts them well, best below 10 flows, and that at 40 flows the queue varies less than predicted because the flows fall out of step. In margay the queue at 40 flows varies 13% less than predicted and repeats 16% more slowly. A window is three packets there. We have not run ns-2, so we cannot say how far margay is from it at 40 flows.

### ns-3 on the same scenario

ns-3 is release 3.49. `reproductions/dctcp-2010/ns-3.cc` builds the scenario from ns-3's own parts: point-to-point links, a RED queue with one threshold and no averaging, `TcpDctcp`, and a `BulkSendApplication` for each flow. Every packet is acknowledged, timestamps are off so that a packet is 1,500 bytes, and the rest of TCP is as ns-3 ships it. The queue is read at the same instants as margay's.

ns-3 was run in two ways. As it ships, a sender brings its window down over the round trip after a cut (proportional rate reduction, RFC 6937) and does not grow it in that round trip. With `--prr=0` it cuts at once and still does not grow it. Linux does what ns-3 ships ([`tcp_cong_control` and `tcp_cwnd_reduction`](https://github.com/torvalds/linux/blob/v6.18/net/ipv4/tcp_input.c) in v6.18). The paper's sender cuts at once and grows its window with every acknowledgement.

margay has all three as the field `reduction` of its DCTCP numbers. ns-3's sender differs from the paper's in four more rules, each read from its code and listed in the preset `ns-3.49`. It starts from a share of all marks. It grows a window by a segment once a window of segments is acknowledged, and keeps that count across a cut. It counts every segment an acknowledgement covers. It starts with ten segments. margay's rows for ns-3 use that preset, with `reduction` set to `Held` for the run that cuts at once. `linux-6.18` differs from `ns-3.49` in two rules: its count starts again at a cut, and its window keeps two segments.

The table shows the same three quantities for six runs. A row of ns-3 follows margay's row under the same rules.

| Flows | Sender | Most queued | Swing | Period |
| --- | --- | --- | --- | --- |
| 2 | margay, `dctcp-2010` | 43 | 10 | 5.32 |
| | margay, `ns-3.49`, cut at once | 43 | 9 | 5.80 |
| | ns-3, cut at once | 42 | 10 | 5.92 |
| | margay, `ns-3.49` | 43 | 14 | 4.59 |
| | ns-3 as it ships | 43 | 17 | 4.98 |
| | margay, `linux-6.18` | 43 | 15 | 4.69 |
| 10 | margay, `dctcp-2010` | 51 | 23 | 2.49 |
| | margay, `ns-3.49`, cut at once | 51 | 29 | 3.05 |
| | ns-3, cut at once | 51 | 28 | 3.04 |
| | margay, `ns-3.49` | 51 | 32 | 2.87 |
| | ns-3 as it ships | 50 | 34 | 2.86 |
| | margay, `linux-6.18` | 51 | 30 | 3.22 |
| 40 | margay, `dctcp-2010` | 81 | 43 | 1.44 |
| | margay, `ns-3.49`, cut at once | 79 | 61 | 1.92 |
| | ns-3, cut at once | 82 | 74 | 1.96 |
| | margay, `ns-3.49` | 80 | 69 | 2.05 |
| | ns-3 as it ships | 82 | 76 | 1.92 |
| | margay, `linux-6.18` | 81 | 75 | 2.22 |

With a window cut at once the two simulators are at most one packet apart on the maximum and on the swing for 2 and 10 flows, and 2.0%, 0.3% and 2.0% apart on the period for 2, 10 and 40.

Holding the window is worth half a round trip a cut. The paper's sender with its window held, which the example also prints, repeats every 5.91, 3.09 and 1.93 round trips, 0.49 to 0.60 more than without. ns-3 cutting at once is 0.52 to 0.60 above the paper's sender in margay. The paper's analysis has no such rule, so the paper's sender is the row that matches the analysis.

Bringing the window down over a round trip cuts it twice where the paper's sender cuts it once. The queue stays above the threshold for longer, and the marks that keep arriving start a second reduction as the first ends. In a trace of one flow of two in ns-3, a window went from 65.8 packets to 58.8 in two reductions in a row, where one cut by half the fraction marked, 5.2% then, would have left 62.4. margay's `Reduction::Prr` does the same. With `ns-3.49` its queue swings by 14 packets and ns-3's by 17, where the analysis gives 11.1. For 10 flows the two agree to one packet on the maximum, two on the swing and 0.4% on the period. For 2 and 40 flows their periods are 7.8% and 6.8% apart, which is not traced. We did not run Linux, so the rows of `linux-6.18` stand beside no measurement.

At 40 flows a window is about three packets. ns-3 sets no least window after a cut for marks, where margay keeps one segment. With a window cut at once the queue swings by 61 packets in margay and by 74 in ns-3, which is not traced. Three senders in ns-3 also entered loss recovery in that run though no packet was dropped.

### Time taken

The table shows the wall time of one simulated second, in which the link carries 833,000 packets. Both simulators ran on one thread on the machine of [performance.md](performance.md), in turn, three times each, and the fastest run is given. ns-3 is built by `reproductions/ns-3.sh`, with `-O3 -march=native` and without logging or assertions, margay with `cargo build --release`.

| Flows | ns-3.49 | margay | Ratio |
| --- | --- | --- | --- |
| 2 | 10.19 s | 0.228 s | 45 |
| 40 | 13.90 s | 0.248 s | 56 |

ns-3 runs 11.7 million events for the second, at 0.9 to 1.2 µs each. margay runs 4.4 to 4.5 million, at 50 to 56 ns each. The two do different work for a packet. ns-3 writes real headers into a buffer of bytes and passes them through an IP layer, a socket with its buffers and an application, which lets it write capture files and exchange packets with real hosts. margay passes a typed value from handler to handler, and its TCP is the rules of a sender and a receiver. A packet and its acknowledgement cross two links each. Counted as four packet-hops, a packet-hop costs 3.1 to 4.2 µs in ns-3 and 68 to 74 ns in margay. The ratio is for this scenario on this machine.

### Two bottlenecks

Section 4.1 of the paper measures DCTCP on a testbed where some flows cross two bottlenecks (its Figure 17). margay gives each of the three groups of senders the measured throughput to within 2.6%, except when its senders keep only one segment while receivers acknowledge every second packet. ns-3's example for this figure gives the group that crosses both bottlenecks less than half of what was measured.

Two switches are connected by 10 Gb/s and every host has 1 Gb/s. Ten senders at the first switch (S1) and ten at the second (S3) send to one receiver at the second. Twenty more at the first (S2) each send to a receiver of their own at the second. The link between the switches and the link to the one receiver are both asked for more than they carry, and the flows of S1 cross both. Switches mark above 20 packets at 1 Gb/s and above 65 at 10 Gb/s, as the paper sets them. The paper does not give its cables, and margay takes 10 µs a link from ns-3's example. The 40 flows start over the first second.

The table gives megabits a second on the wire from one sender, averaged over its group, in the fifth second. ns-3 reports the bytes its applications receive. Its numbers are scaled by 1502/1448 here, the packet over its payload. The testbed's receivers acknowledged every second packet, and so do ns-3's unless a row says otherwise. In margay's rows that say so, a lone packet is acknowledged after 200 ms and a sender waits 1 s at least, which are ns-3's timers, and an acknowledgement of the paper's sender counts for the two segments it may cover. The rows of `linux-6.18` are that preset with the timers of the row.

| Run | S1, across both | S3, across one | S2 |
| --- | --- | --- | --- |
| Paper, testbed | 46 | 54 | about 475 |
| margay, `dctcp-2010`, every packet acknowledged | 44.8 | 55.2 | 477.6 |
| margay, `linux-6.18`, every packet acknowledged | 45.3 | 54.7 | 477.3 |
| margay, `linux-6.18`, every second packet acknowledged | 45.3 | 54.7 | 477.3 |
| margay, `dctcp-2010`, every second packet acknowledged | 0.1 | 99.9 | 500.0 |
| margay, `dctcp-2010` keeping two segments, every second packet acknowledged | 44.9 | 55.1 | 477.6 |
| ns-3.49, its example unchanged | 21.7 | 78.3 | 489.0 |
| ns-3.49, with a device queue of one packet | 7.1 | 92.9 | 496.3 |
| ns-3.49, and the paper's thresholds | 0.5 | 99.5 | 499.6 |
| ns-3.49, and every packet acknowledged | 37.8 | 62.2 | 480.9 |
| ns-3.49, the paper's thresholds and two segments kept | 1.3 | 98.7 | 499.2 |

A window is one or two packets here. The round trip of an S3 flow holds 5.4 packets with nothing queued, so the 20 flows to the one receiver share about 25 packets at the threshold. A sender with one packet out gets no acknowledge until the receiver's timer ends, so the result depends on the least window a sender keeps.

The field `min_cwnd` is the number of segments a sender keeps when marks cut its window. The paper gives none, so `dctcp-2010` has one, and `linux-6.18` has Linux's two (`dctcp_ssthresh`). With every second packet acknowledged, the paper's sender leaves S1 with 0.1 Mb/s at ns-3's timers, 0.7 with a wait of 40 ms and a minimum RTO of 200 ms, and 11.6 with 1 ms and 10 ms. Linux's gives 45.3 at all three, and the paper's sender keeping two segments gives 44.9. So the least window alone decides it in margay, and the testbed's numbers are those of a sender that keeps two.

ns-3's example is `examples/tcp/dctcp-example.cc`. Its header gives 23, 74 and 471 Mb/s as its results before scaling, and says that the paper's could likely be reached by tuning the thresholds of its RED queues. It marks at random between 20 and 60 packets at 1 Gb/s and between 50 and 150 at 10 Gb/s, where the paper has one threshold. A network device in ns-3 also has a queue of 100 packets of its own below the RED queue, which RED does not count, so its queues are longer than its thresholds say.

The first three changed rows take the example toward the paper's setting one step at a time. With the device queue at one packet, and then with the paper's thresholds, the senders of S1 get almost nothing, as margay's do when they keep one segment. With an ACK for every packet they get 37.8 Mb/s.

In ns-3 a least window of two segments is not enough. `TcpDctcp` sets no least window after a cut for marks, and a subclass that keeps its threshold at two segments, run with the paper's thresholds and every second packet acknowledged, still gives S1 1.3 Mb/s: the last row. A trace of one of its senders shows why. It sent two segments together, and both were acknowledged 200.6 ms later, by the receiver's timer of 200 ms. When the mark changes between the two segments of a pair, ns-3's receiver sends an acknowledgement for what came before (`TcpDctcp::CeState0to1`), which in the trace covered neither segment, and sending any acknowledgement clears the count of segments that wait for one (`TcpSocketBase::SendEmptyPacket`). The pair then waits for a third segment, which a window of two cannot send. This is our reading of the two functions and of one trace, and ns-3's authors have not seen it. margay's receiver ACKs the segment it holds with that segment's own mark and holds the new one, so the ACK lets the next segment out.

On the machine of [performance.md](performance.md), ns-3's example takes 177 s for the five simulated seconds and one run of margay's takes 2.0 s. The two are not the same model, as the table shows.

### Repeating a run

ns-3's manual says that with its fixed default seed "each run of the program will yield identical results", and that events scheduled for the same time run in the order they were scheduled. Two runs of the program printed the same link here. margay states more and tests it: a run gives the same checksum on the sequential executor and on the parallel one with any number of threads, on x86-64 and on ARM64. ns-3.49 has no executor on several threads in its tree. Its distributed executor runs over MPI, and we did not find in its documentation whether a distributed run gives the result of a sequential one.

### Differences

- The model acknowledges every packet unless `delayed_ack` is set. Then a receiver ACKs every second packet, and the one it holds when the mark of the next differs, as the paper's does. The analysis and the comparison with ns-3 on one link were run with every packet acknowledged in both simulators.
- The model has no handshake, no receive window and no selective acknowledgement.
- `linux-6.18` is written from Linux's `tcp_cwnd_reduction`, `tcp_cong_avoid_ai` and `dctcp_ssthresh`, in bytes where Linux counts packets. It was not compared with Linux. `ns-3.49` is written from ns-3's code and compared with ns-3 above.
- The share of marked packets is kept as an integer in parts of 2²⁰, so that a run gives the same checksum on every machine.
- The paper gives the fraction of bytes marked no first value. `dctcp-2010` starts from none, so its first cut changes nothing, and `linux-6.18` and ns-3 start from all (`dctcp_alpha_on_init`, `DctcpAlphaOnInit`). Every number here is taken long after the start, and the start still moves the period of `dctcp-2010`, by 0.4% with 2 flows and by 3% with 40. For short flows the start will matter more.
- A packet in ns-3 has 2 bytes of PPP header more. Its links are set 1502/1500 faster, so that a packet takes 1.2 µs in both.
- Section 4 of the paper is measured on a testbed of 45 servers with traffic from a production cluster. It is not reproduced: margay has no generator for that traffic yet.
- ns-2, which the paper used, was not built here. htsim has a DCTCP sender, but its queue marks a packet as it leaves, where the paper marks it as it arrives, and none of its built programs use it.

### To run it again

```console
$ cargo run --release --example dctcp_2010
$ cargo run --release --example dctcp_2010 -- 40 1
$ cargo run --release --example dctcp_2010_bottlenecks
$ cargo run --release --example dctcp_2010_bottlenecks -- 200 1000
```

The first prints three rows for each of five senders. The second times 40 flows for one simulated second. The third prints the rows of the two bottlenecks, and the fourth prints them with every second packet acknowledged: the wait for a lone packet and the least minimum RTO of a sender, in milliseconds. Tests check both in release builds. The tests in `tests/tcp.rs` check the first two rows of the first table on every run of CI, each way to shrink a window against what it does in the round trip after a cut, and the loss recovery of the model against arithmetic done by hand.

```console
$ reproductions/ns-3.sh reproductions/dctcp-2010/ns-3.cc --flows=2
$ reproductions/ns-3.sh reproductions/dctcp-2010/ns-3.cc --flows=2 --prr=0
$ reproductions/ns-3.sh reproductions/dctcp-2010/ns-3.cc --flows=40 --time=1
$ reproductions/ns-3.sh reproductions/dctcp-2010/ns-3-example.patch
$ reproductions/ns-3.sh reproductions/dctcp-2010/ns-3-example.patch --deviceQueue=1p \
    --minTh1=19 --maxTh1=19 --minTh10=64 --maxTh10=64 --delAckCount=1
```

`reproductions/ns-3.sh` fetches ns-3 at the commit of release 3.49 into `target/ns-3`, builds it, compiles the program it is given against it, and runs it. The first run took 4 minutes 22 seconds on two cores here, and later runs skip the build. It needs git, cmake, ninja, patch and a g++ with C++23. `NS3` names another directory to keep ns-3 in. A program runs in a directory of its own under `target/reproductions`, where its output files land.

The second run cuts at once, and the third times one simulated second. The fourth is ns-3's example for the two bottlenecks, `examples/tcp/dctcp-example.cc`, which writes its averages to `dctcp-example-fairness.dat`. `ns-3-example.patch` is applied to a copy of it and adds the switches the table needs: `--deviceQueue`, the two thresholds of the RED queues at each speed, `--delAckCount`, and `--leastWindow` for a sender that keeps that many segments. Without switches it gives the numbers of the unchanged example. The fifth is the row with every packet acknowledged. The thresholds are one below the paper's because the device queue holds a packet that RED does not count, as in `ns-3.cc`.

The crate is `src/` and is under the MIT licence. `ns-3.cc` is ours, under the same licence, and links ns-3. The patch changes a file of ns-3 and is under GPL-2.0-only, as that file is.

## The square root law

[Mathis, Semke, Mahdavi and Ott](https://doi.org/10.1145/263932.264023) (CCR 1997) give the rate of a long TCP flow that loses a share p of its packets as MSS/RTT × C/√p. They derive C for four cases (their Table 1) and check the law in ns version 1. margay's flow follows the law. Its C is the same for every segment size and round trip tried, and at one packet lost in 10,000 it is 1.3% to 2.3% below the four derived values. It stays below them because a sawtooth made of round trips is longer than the law's, which a test checks by hand. The paper's fits to its own simulations are 3% and 5% above margay's best numbers, which is not explained.

### What was run

margay is `examples/mathis_1997.rs`. One sender and one receiver attach to one switch on links of 100 Gb/s, so that nothing queues, as in the paper's Section 3.1. The link from the sender loses packets, either every nth or each with the same chance. Acknowledgements return on a link that loses nothing. The paper does not say whether its link lost acknowledgements.

The sender is NewReno as `Config::new` gives it, with a minimum RTO of 1 s at least. Segments are 1,460 bytes and a round trip is 60 ms unless stated. A run lets 50 losses pass and then measures 400 for losses every so many packets and 4,000 for losses by chance. C is the segments acknowledged in a round trip, times the root of the share of packets the link lost.

### Results

The table gives C. In the third column a receiver ACKs every second packet and the sender counts each acknowledgement once, as the paper's derivation has it. In the fourth the sender counts it for the two segments it covers (RFC 3465).

| Losses | One packet lost in | Every packet acknowledged | Every second | Every second, counted for two |
| --- | --- | --- | --- | --- |
| Every so many | derived in the paper | 1.22 | 0.87 | |
| | 100 | 1.076 | 0.761 | 1.043 |
| | 300 | 1.151 | 0.784 | 1.151 |
| | 1,000 | 1.170 | 0.809 | 1.160 |
| | 3,000 | 1.190 | 0.832 | 1.191 |
| | 10,000 | 1.205 | 0.855 | 1.205 |
| By chance | derived in the paper | 1.31 | 0.93 | |
| | 100 | 1.157 | 0.752 | 1.116 |
| | 300 | 1.229 | 0.838 | 1.216 |
| | 1,000 | 1.274 | 0.882 | 1.269 |
| | 3,000 | 1.287 | 0.902 | 1.285 |
| | 10,000 | 1.292 | 0.909 | 1.291 |

With segments of 536, 1,460 and 4,312 bytes and with 3, 30 and 300 ms each way, a loss every 1,000 packets gives a C of 1.1700 in all nine runs.

The law leaves out the times a sender RTOs. With losses by chance at one in 100, margay's sender does so 62 to 123 times in the 4,000 losses measured. At one in 1,000 it does so 6 or 7 times, and at one in 10,000 at most once. With a loss every so many packets it never does.

The law's sawtooth has no round trips in it, and a real one does. For a loss every 1,000 packets the arithmetic is short. A cut finds 50 segments unacknowledged and leaves 25. The round trip of the repair sends 25, the next 25 send 25 to 49, and the one the next loss falls in sends 50. That is 1,000 packets in 27 round trips, and C is 999/27/√1000, or 1.170. The law's own sawtooth takes 25.8. `tests/tcp.rs` checks the 27 round trips, the 25 segments and the C on every run of CI.

The paper's 0.87 and 0.93 hold for a sender that counts an acknowledgement once, however many segments it covers. Linux and ns-3 count every segment covered (`tcp_cong_avoid_ai`, `TcpLinuxReno`). Counted for two, C is within 1% of the column with every packet acknowledged from one in 300 on.

Section 3.5 of the paper fits C to its own simulations. For NewReno it gives 1.357 ± 0.055 with every packet acknowledged and 0.935 ± 0.045 with every second. margay's 1.292 and 0.909 are 5% and 3% below. The paper's fits are over runs at many shares lost, and leave out runs in which a sender timed out. We did not build ns version 1, and the difference is not traced.

This comparison found one error, which is removed. A window grew by RFC 5681's equation 3 in whole bytes, which loses half a byte with each acknowledgement, of the 9 bytes an acknowledgement is worth at 160 segments. C at one in 10,000 was 1.176. A window now keeps the part of a byte (`Increase::PerAck`), or grows by a segment once a window is acknowledged, as the RFC recommends and Linux and ns-3 do (`Increase::PerWindow`).

### Differences

- The sender is NewReno. The paper also fits Tahoe, Reno, SACK and FACK, which margay does not have.
- Sections 3.2 and 3.3 of the paper, where queues add to the round trip, and its measurements on the Internet are not reproduced.
- The share lost is counted on the sender's link, where it is the share set to within 1%.

### To run it again

```console
$ cargo run --release --example mathis_1997
$ cargo run --release --example mathis_1997 -- chance 1000 2 1460 30
```

The first prints the table and takes about a minute. The second prints one run: losses by chance of one packet in 1,000, every second packet acknowledged, segments of 1,460 bytes and 30 ms each way.

## CUBIC

[RFC 9438](https://www.rfc-editor.org/rfc/rfc9438) (Xu, Ha, Rhee, Goel and Eggert, August 2023) specifies CUBIC. Its Section 5 derives the average window of a flow that loses one packet in every 1/p: 1.054 (RTT/p)^0.75 segments, or Reno's window where that is larger. Where Reno's window is larger, margay's CUBIC has the window of margay's Reno within 4%. Where the cubic function is larger, margay follows that function from each loss to the next within 2% in time and 1% in window. Its average over 200 losses is then 6.8% and 8.0% above the RFC's figure, because the figure is a limit that the function itself approaches slowly.

### What was run

margay is `examples/rfc_9438.rs`. The model is `src/model/tcp/cubic.rs`, written from the text of the RFC in integers: bytes, microseconds and an integer cube root. One sender and one receiver attach to one switch on links of 100 Gb/s, so that nothing queues. Link delays are set so that a round trip is 100 ms or 10 ms to the picosecond, as in the RFC's Tables 1 and 2. The link from the sender loses every nth packet, which is the loss model of the RFC's derivation.

C is 0.4 and beta 0.7. Fast convergence is off, as Section 4.7 says it should be for a flow that is alone. The initial window is 10 segments and the minimum RTO 1 s. HyStart++ is not written, so slow start ends at the first loss. A run lets 50 losses pass and then measures 200. No run has a timeout.

### Results

The first table gives the average window in segments at a round trip of 100 ms, where the cubic function is above Reno's window. The third column follows the RFC's function, 0.4 (t - K)^3 + W_max, in floating point: it starts from the first window that margay measured, and takes each next W_max from the function at the moment it has sent 1/p packets.

| One packet lost in | margay | The function followed | RFC 9438, Table 1 | margay with fast convergence |
| --- | --- | --- | --- | --- |
| 10,000 | 200.2 | 205.1 | 187 | 172.4 |
| 100,000 | 1,142.3 | 1,158.8 | 1,054 | 1,005.5 |

margay is 2.4% and 1.4% below the function followed. A stage of margay's flow has one round trip of fast recovery in about 50 and 88, in which the window does not grow, and the function has none. We did not trace the difference further.

Both are above the RFC's figure. The derivation assumes that every loss finds the window the loss before it found. That window is a fixed point of the function, and the function approaches it slowly: the next W_max is W_max + 0.4 (T - K)^3, where T is the time the stage takes, so the slope at the fixed point is 1 and the distance shrinks as one over the root of the number of losses. By our arithmetic on the function alone at 100 ms and one in 100,000, a flow that begins 20% above the fixed point is 12.4% above it after 50 losses, 6.3% after 250, 3.1% after 1,000 and 0.3% after 100,000. A flow that begins 20% below is 9.7% below after 50 and 5.2% after 250. Slow start leaves a flow above. A test in `tests/tcp.rs` checks each stage against the function at a round trip of 60 ms and one packet lost in 30,000: the next loss comes within 2% of the function's time and finds a window within 1% of the function's.

With fast convergence the average is 8% and 5% below the RFC's figure. On the way down every loss finds a window below the last W_max, so every loss takes the lower W_max of Section 4.7.

The second table gives the average window where Reno's window is larger and CUBIC is to have it (Section 4.3). margay's Reno is the C measured in [the square root law](#the-square-root-law) at that loss rate, which does not depend on the round trip, times the root of 1/p.

| Round trip | One packet lost in | margay's CUBIC | margay's Reno | √(1.5/p) | RFC 9438 |
| --- | --- | --- | --- | --- | --- |
| 100 ms | 100 | 10.4 | 10.8 | 12.2 | 12 |
| 100 ms | 1,000 | 37.9 | 37.0 | 38.8 | 38 |
| 10 ms | 100 | 10.4 | 10.8 | 12.2 | 12 |
| 10 ms | 1,000 | 36.8 | 37.0 | 38.7 | 38 |
| 10 ms | 10,000 | 120.8 | 120.5 | 122.3 | 120 |
| 10 ms | 100,000 | 385.4 | 385.8 | 387.3 | 379 |

At 100 ms and one in 1,000 the cubic function reaches Reno's window late in a stage, and CUBIC is 2.4% above Reno. In the other rows it is 0.1% to 4% from Reno. The RFC's 12 and 38 are √(1.5/p) rounded down, and margay's Reno is below that for the reason the section above gives.

Unit tests in `cubic.rs` check the arithmetic against the RFC's equations: K for a W_max of 1,000 segments is 9.0856 s, the window is back at W_max within a segment at 9.1 s, and after a timeout K is 0.

### Differences

- HyStart++ (RFC 9406), which the RFC says a sender should use, is not written.
- The model follows the RFC. Linux's `tcp_cubic.c` and ns-3.49's `TcpCubic` are not compared with it yet.
- The rows of the RFC's tables from one in 1,000,000 on are not run. At 100 ms a stage there takes about 38 s, and the distance from the fixed point after 250 losses would be as large as above.

### To run it again

```console
$ cargo run --release --example rfc_9438
$ cargo run --release --example rfc_9438 -- 100 100000
```

The first prints both tables and takes about half a minute. The second prints one run: a round trip of 100 ms and one packet in 100,000 lost.

## Buffer sizing

[Appenzeller, Keslassy and McKeown](https://doi.org/10.1145/1015467.1015499) (SIGCOMM 2004) say that n long TCP flows keep a link busy behind a buffer of RTT × C/√n packets, where the rule of the time asked for RTT × C. They check it in ns-2 and on a router. margay and ns-2.35 run the same scenario here, and agree on the share of the link used to 0.6 points in all 16 rows of the paper's table. Both confirm the rule: 97.8% or more of the link is used with the rule's buffer and 99.7% or more with twice it. With half of it both give 90% to 95%, where the paper's ns-2 column has 94.7% to 99.2%. The paper does not give the round trips of its flows, and their spread alone moves that number by ten points in both simulators.

### What was run

margay is `examples/appenzeller_2004.rs`, and ns-2 is `reproductions/appenzeller-2004/ns-2.tcl`, on ns-2.35 as Ubuntu 24.04 packages it. Senders at one switch send to a receiver at another over a link of 155 Mb/s with packets of 1,500 bytes, as in the paper's Section 5.2. The buffer is the paper's, in packets, and drops an arrival when it is full. The paper's RTT × C of 1,291 packets is a round trip of 100 ms at that speed.

The paper gives nothing else about the runs behind its table, so the rest is our choice, the same in both simulators. Round trips are uniform from 80 to 120 ms. Flows start over the first 20 s, and the link is watched from 100 s to 400 s. The sender is NewReno with no limit on its window and a least timeout of 1 s, which ns-2 took as its default in 2001. ns-2.35 has 200 ms. ns-2's sender is `Agent/TCP/Newreno` without limited transmit, which margay does not have. The paper used TCP Reno.

### Results

The table gives the percent of the link used. The first three columns of numbers are the paper's: the least its model allows, its ns-2 runs, and its router, a Cisco GSR 12410.

| Flows | Buffer, times the rule | Packets | Model | ns-2 | Router | ns-2.35 here | margay |
| --- | --- | --- | --- | --- | --- | --- | --- |
| 100 | 0.5 | 64 | 96.9 | 94.7 | 94.9 | 90.6 | 90.1 |
| | 1 | 129 | 99.9 | 99.3 | 98.1 | 98.1 | 97.8 |
| | 2 | 258 | 100 | 99.9 | 99.8 | 99.8 | 99.7 |
| | 3 | 387 | 100 | 99.8 | 99.7 | 100.0 | 100.0 |
| 200 | 0.5 | 46 | 98.8 | 97.0 | 98.6 | 93.2 | 93.1 |
| | 1 | 91 | 99.9 | 99.2 | 99.7 | 99.2 | 99.2 |
| | 2 | 182 | 100 | 99.8 | 99.8 | 99.9 | 99.9 |
| | 3 | 273 | 100 | 100 | 99.8 | 100.0 | 100.0 |
| 300 | 0.5 | 37 | 99.5 | 98.6 | 99.6 | 93.8 | 94.3 |
| | 1 | 74 | 100 | 99.3 | 99.8 | 99.5 | 99.5 |
| | 2 | 148 | 100 | 99.9 | 99.8 | 100.0 | 100.0 |
| | 3 | 222 | 100 | 100 | 100 | 100.0 | 100.0 |
| 400 | 0.5 | 32 | 99.7 | 99.2 | 99.5 | 94.2 | 94.8 |
| | 1 | 64 | 100 | 99.8 | 100 | 99.5 | 99.6 |
| | 2 | 128 | 100 | 100 | 100 | 100.0 | 100.0 |
| | 3 | 192 | 100 | 100 | 100 | 100.0 | 100.0 |

Both simulators ran with seed 1. With seeds 1 to 5 margay gives 89.8 to 91.0 in the first row and 94.8 to 95.0 for 400 flows behind 32 packets. The buffers of the two simulators drop about the same number of packets: 65,796 and 64,220 in the first row, and 278,808 and 261,413 for 400 flows behind 32 packets.

### What the paper does not give

The spread of round trips decides how far the flows fall into step. The table gives the percent used in margay and, after the stroke, in ns-2.35, for four rows of the table above.

| Round trips, ms | 100 flows, 64 packets | 100, 129 | 400, 32 | 400, 64 |
| --- | --- | --- | --- | --- |
| all 100 | 86.7 / 87.6 | 84.8 / 85.9 | 94.0 / 96.0 | 94.1 / 95.0 |
| 98 to 102 | 97.2 / 97.1 | 98.3 / 98.0 | 99.8 / 99.6 | 100.0 / 100.0 |
| 95 to 105 | 97.2 / 97.2 | 98.3 / 98.3 | 98.9 / 98.7 | 100.0 / 100.0 |
| 90 to 110 | 95.2 / 95.3 | 98.2 / 98.3 | 96.9 / 96.4 | 99.9 / 99.9 |
| 80 to 120 | 90.1 / 90.6 | 97.8 / 98.1 | 94.8 / 94.2 | 99.6 / 99.5 |
| 60 to 140 | 87.7 / 89.4 | 97.2 / 97.8 | 94.1 / 93.6 | 99.0 / 98.9 |
| 20 to 180 | 90.7 / 93.4 | 97.3 / 98.5 | 94.4 / 94.0 | 98.6 / 98.6 |

With round trips all alike, every flow loses a packet in the same round trip and the link empties. A spread of a few percent is enough to end that, and a wider one lowers the share used again when the buffer is half the rule's. The two simulators follow each other through all of it: within 0.6 points from the second row to the fifth, within 1.7 in the sixth and within 2.7 in the last. With the rule's buffer or more, the spread matters little once it is not zero.

The sender matters as much. ns-2.35 was also run with the senders the paper may have had, with round trips from 80 to 120 ms. The columns are the same four rows.

| Sender in ns-2.35 | 100, 64 | 100, 129 | 400, 32 | 400, 64 |
| --- | --- | --- | --- | --- |
| NewReno, as above | 90.6 | 98.1 | 94.2 | 99.5 |
| NewReno with limited transmit | 90.4 | 98.2 | 95.7 | 99.7 |
| SACK with limited transmit | 91.1 | 98.3 | 95.4 | 99.6 |
| Reno | 81.1 | 94.5 | 89.5 | 98.3 |
| Reno with limited transmit | 80.8 | 94.0 | 90.2 | 98.2 |
| Reno, limited transmit, a window of 20 packets at most | 81.1 | 96.7 | 90.2 | 97.9 |
| Reno, all of that, and a least timeout of 200 ms | 85.6 | 96.5 | 97.1 | 99.9 |
| The paper's ns-2 column | 94.7 | 99.3 | 99.2 | 99.8 |

Reno, which the paper names, uses 5 to 10 points less of the link than NewReno behind half the rule's buffer. No row reaches the paper's column in all four places. With round trips from 90 to 110 ms NewReno gives 95.3, 98.3, 96.4 and 99.9. We cannot say what the paper ran, and its conclusion does not depend on it: with the rule's buffer every sender but Reno uses 98% or more.

### Time taken

On the machine of [performance.md](performance.md), start to exit, the best of three runs taken in turn: 100 flows behind 64 packets take ns-2.35 7.96 s and margay 2.26 s, and 400 flows behind 64 packets take 12.62 s and 2.74 s. That is 3.5 and 4.6 times, for 400 simulated seconds.

### Differences

- margay's window has no limit from the receiver. ns-2's has one, set to 100,000 packets here.
- ns-2's sender opens with a packet of 40 bytes in place of a handshake, counts its timers in ticks of 10 ms, and waits 3 s at first where margay waits 1 s.
- The two draw round trips and start times from different random numbers, so only the shares are compared.
- The paper's model column and its other figures, on short flows and on mixes of flows, are not reproduced.

### To run it again

```console
$ cargo run --release --example appenzeller_2004
$ cargo run --release --example appenzeller_2004 -- 100 64 80 120 1
$ sudo apt install ns2
$ ns reproductions/appenzeller-2004/ns-2.tcl 100 64 80 120 1
$ ns reproductions/appenzeller-2004/ns-2.tcl 100 64 80 120 1 Reno 0.2 1 20
```

The first prints the paper's table with margay's column and takes under a minute. The second is one run: 100 flows, 64 packets, round trips from 80 to 120 ms, seed 1. The fourth is the same run in ns-2, and the fifth takes the sender, the least timeout in seconds, limited transmit and the most a window may hold. A test in `tests/tcp.rs` holds three rows of margay within one point of ns-2.35's numbers in release builds.

## Next

The table lists results chosen for reproduction, with what each paper says about its own simulations. Each row was read from the paper or the page named.

| Paper | Simulator of its authors | Simulated network | Claim to reproduce |
| --- | --- | --- | --- |
| [Fine-grained TCP retransmissions](https://www.pdl.cmu.edu/ftp/Storage/sigcomm147-vasudevan.pdf), SIGCOMM 2009 | ns-2, and two clusters | One client and 4 to 128 servers on one switch at 1 Gb/s, 32 kB of buffer a port, a round trip of 100 µs; a block of 1 MB striped over the servers and asked for again when it has arrived, 200 times | With a least timeout of 200 ms goodput falls by nearly an order of magnitude at 8 servers. With 1 ms the client's link is full for 8 to 16 servers and half used at 128 |
| [pFabric](https://people.csail.mit.edu/alizadeh/papers/pfabric-sigcomm13.pdf), SIGCOMM 2013 | ns-2 | 144 hosts, 9 leaf and 4 spine switches, 10 Gb/s to hosts and 40 Gb/s between switches; flows from the web search and data mining size distributions, arriving as a Poisson process | Average completion time within 0.7% to 17.8% of an ideal scheduler for web search and 1.7% to 10.6% for data mining, at loads from 10% to 80% |
| [Homa](https://doi.org/10.1145/3230543.3230564), SIGCOMM 2018 | OMNeT++ | 144 hosts in 9 racks, 10 Gb/s and 40 Gb/s, 250 ns inside a switch; five workloads, among them the web search of the DCTCP paper | At 80% load the 99th percentile slowdown of the shorter half of flows is at most 2.2 |
| [HPCC](https://liyuliang001.github.io/projects/hpcc/index.html), SIGCOMM 2019 | ns-3, [published](https://github.com/alibaba-edu/High-Precision-Congestion-Control) | Web search and Hadoop flows at 30%, 50% and 70% load, against DCQCN and TIMELY | Completion times up to 95% shorter than with DCQCN, as its project page sums up |
| [Opera](https://www.usenix.org/conference/nsdi20/presentation/mellette), NSDI 2020 | htsim, [published](https://github.com/TritonNetworking/opera-sim) | 648 hosts in 108 racks at 10 Gb/s, connected by 6 circuit switches that change one at a time; NDP for flows under 15 MB and RotorLB above. In the paper (Section 4) a switch changes every 6ε with ε = 90 µs, a change takes on the order of 10 µs, and a cycle through all circuits takes 10.8 ms. The topology file that the simulator's scripts load differs: a step every 60.5 µs, of which 10 µs is the change, each switch every sixth step, and a cycle of 6.534 ms | With data mining flows it serves 40% load where a folded Clos and an expander of the same cost saturate past 25%. In a shuffle of 100 kB flows the 99th percentile completes in 60 ms against 227 ms and 223 ms |
| [PowerTCP](https://www.usenix.org/conference/nsdi22/presentation/addanki), NSDI 2022 | ns-3, [published](https://github.com/inet-tub/ns3-datacenter) | Against DCQCN, TIMELY and HPCC at 60% load | Tail completion times of short flows 80% lower than DCQCN and TIMELY and 33% lower than HPCC |

Congestion control for TCP is reproduced in the order of the signal each algorithm reads, because a simulator is right for a study when the signal its controller reads is right. Loss is checked by the square root law and by buffer sizing, ECN marks by DCTCP, and the time between losses by CUBIC. Next are the two signals that depend most on timing: delay, with Vegas, whose backlog at equilibrium its paper states in packets, and delivery rate with the minimum RTT, with BBR. BBR needs pacing, a rate sample per ACK and SACK, which the sender does not have. BBRv3 is specified by [draft-ietf-ccwg-bbr](https://datatracker.ietf.org/doc/draft-ietf-ccwg-bbr/), and its published results are measurements, so its comparison is with a second implementation. ns-3.49 has `TcpCubic`, `TcpVegas` and `TcpBbr`, which is BBR version 1.

ns-2, which four of these papers used, runs here as Ubuntu packages it, so each of them can be compared with a new run of its own simulator. Incast needs little beyond the TCP sender that is written: a client that asks again when a block has arrived, which the inputs of a run cannot yet say. Opera is the first result on a network whose circuits change, and waits for the model of [design.md](design.md#optical-circuit-switches). pFabric comes next among the others: Homa uses its network, compares against it, and shares its web search workload. Its network, the two size distributions and Poisson arrivals are written ([workloads.md](workloads.md)). It still needs a queue that serves and drops by a priority carried in the packet, its sender, completion times by flow size, and the ideal scheduler its results are measured against.
