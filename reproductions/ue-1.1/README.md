# Ultra Ethernet

[Ultra Ethernet](https://ultraethernet.org/) 1.1 sprays the packets of a connection over many paths and holds one window for all of them: its congestion control, NSCC, reads ECN marks and delay. The reference is [uet-htsim](https://github.com/ultraethernet/uet-htsim), the simulator of the consortium. On the same flows the median and the last flow completion time (FCT) have ranges over four seeds that overlap in all twelve cases below, and margay takes a third to a fifth of the time.

## What was run

margay is `examples/ue_1_1.rs`. The transport, `src/model/uet.rs`, is written from the text of the standard and runs with uet-htsim's numbers, the preset `uet-htsim-65ea315`. uet-htsim is commit `65ea315`, run as `htsim_uec -sender_cc_only`. Both read the connection matrices that come with uet-htsim.

The network is a fat tree at 100 Gb/s with 1 µs a link. Packets are 4,150 bytes, and a flow has 64 entropy values. Switches mark from 0.2 to 0.8 of a BDP and trim at one. Where they drop instead, a queue holds five.

## Results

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

## Differences

- The standard and its simulator differ in one rule that matters here. An ACK for a packet that was sent again more than once has no valid RTT. The standard then leaves the window as it is (Section 3.6.13.5), and uet-htsim goes on with the average delay. The table has uet-htsim's rule on both sides. With the standard's, margay sends 5% more packets again in the incast of 127, 76,099 and 76,169 with two seeds.
- margay sends 2% to 6% more packets again in the incast of 15. This is not traced.
- In one run of four of the incast of 127 a packet waited for its RTO. We traced such a packet in another incast. NACKs had cut the window to one packet after it left, so nothing more could leave. It had not asked for an ACK, and too few bytes had arrived to cause one. The standard has no rule for this case.
- Three rules in which margay differs on purpose are in the notes of the preset ([uet-htsim-65ea315](../../src/model/presets/uet-htsim-65ea315.md)).
- Not compared: receiver credit (RCCC), which margay does not have, and several planes, which this commit of uet-htsim refuses.

## Time taken

The table shows wall time for the whole program on the machine of [performance.md](../../docs/performance.md), one thread each, the best of three runs.

| Flows | uet-htsim | margay | Ratio |
| --- | --- | --- | --- |
| Permutation of 1,024 | 9,493 ms | 1,940 ms | 4.9 |
| 127 to 1 | 691 ms | 218 ms | 3.2 |

## To run it again

```console
$ htsim_uec -tm connection_matrices/incast.cm -sender_cc_only -end 30000 -seed 1
$ cargo run --release --example ue_1_1 -- 4 incast.cm seed=1
$ cargo run --release --example ue_1_1 -- 8 perm_128n_128c_2MB.cm seed=1 spraying=oblivious
$ cargo run --release --example ue_1_1 -- 4 incast.cm seed=1 trim=0 reordering=18
```

The first argument is the number of ports of a switch: 4, 8 and 16 give 16, 128 and 1,024 hosts.
