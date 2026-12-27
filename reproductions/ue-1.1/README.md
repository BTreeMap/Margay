# Ultra Ethernet

[Ultra Ethernet](https://ultraethernet.org/) 1.1 sprays the packets of a connection over many paths and limits all of them together: by a window at the sender that follows ECN marks and delay (NSCC), by credit from the receiver (RCCC), or by both. The reference is [uet-htsim](https://github.com/ultraethernet/uet-htsim), the simulator of the consortium. On the same flows the median and the last flow completion time (FCT) under NSCC have ranges over four seeds that overlap in all twelve cases below, and in four more with slow links that compare schemes of packet spraying, [REPS](https://doi.org/10.1145/3767295.3769320) (Bonato et al., EuroSys 2026) among them. Under RCCC, alone or with NSCC, the ranges overlap or are less than 1% apart. margay takes a ninth to two fifths of the time.

## What was run

margay is `examples/ue_1_1.rs`. The transport, `src/model/uet.rs`, is written from the text of the standard and runs with uet-htsim's numbers, the preset `uet-htsim-65ea315`. uet-htsim is commit `65ea315`, run as `htsim_uec` with `-sender_cc_only`, `-receiver_cc_only`, or `-sender_cc -receiver_cc`. Both read the connection matrices that come with uet-htsim.

The network is a fat tree at 100 Gb/s with 1 µs a link. Packets are 4,150 bytes, and a flow has 64 entropy values. Switches mark from 0.2 to 0.8 of a BDP and trim at one. Where they drop instead, a queue holds five. With RCCC the port that faces a host does not mark.

## NSCC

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
| | margay | 190.0 to 193.8 | 192.6 to 202.0 | 0 |
| Permutation of 128 | uet-htsim | 193.7 to 194.3 | 201.7 to 205.6 | 0 to 5 |
| | margay | 193.1 to 195.6 | 201.9 to 206.4 | 0 to 5 |
| Permutation of 1,024 | uet-htsim | 195.8 to 196.1 | 204.0 to 208.2 | 3 to 13 |
| | margay | 195.6 to 196.2 | 205.4 to 210.2 | 1 to 20 |
| Permutation of 128, oblivious | uet-htsim | 201.5 to 204.4 | 239.4 to 250.9 | 120 to 342 |
| | margay | 202.6 to 204.7 | 226.5 to 269.8 | 186 to 289 |
| Permutation of 128, bitmap | uet-htsim | 193.8 to 195.0 | 203.9 to 207.1 | 0 to 12 |
| | margay | 192.9 to 195.5 | 200.7 to 208.2 | 0 to 7 |
| Permutation of 128, switches drop | uet-htsim | 193.7 to 194.3 | 203.2 to 206.4 | 0 |
| | margay | 193.1 to 195.4 | 201.9 to 206.4 | 0 |
| 15 to 1, switches drop | uet-htsim | 2,297 to 2,374 | 2,704 to 2,746 | 417 to 435 |
| | margay | 2,334 to 2,443 | 2,744 to 2,760 | 424 to 434 |
| The same, losses found early | uet-htsim | 2,049 to 2,149 | 2,448 to 2,469 | 431 to 450 |
| | margay | 1,954 to 2,184 | 2,468 to 2,477 | 424 to 435 |

In the last row uet-htsim runs with `-sleek`, which counts the packets that arrived out of order, and margay with a reordering window of 18 µs, one and a half base RTTs.

## Packet spraying around slow links

A sender picks an entropy value for each packet, and the standard leaves the choice to it. The table compares four schemes in a permutation of 1,024 hosts in which eight core switches send to the first pod at a quarter of the speed, uet-htsim's `-failed 8`. The receiver ACKs every packet, and a flow has 128 entropy values. FCT is in microseconds, each a range over four seeds.

| Scheme | Simulator | Median FCT | 99th | Last FCT | Sent again |
| --- | --- | --- | --- | --- | --- |
| oblivious | uet-htsim | 200.8 to 201.5 | 253.0 to 259.8 | 265.6 to 298.3 | 3,434 to 3,826 |
| | margay | 200.4 to 202.1 | 245.2 to 260.2 | 275.3 to 288.8 | 3,139 to 3,666 |
| bitmap | uet-htsim | 194.5 to 194.7 | 212.0 to 215.9 | 220.0 to 223.5 | 640 to 724 |
| | margay | 194.5 to 194.9 | 210.5 to 213.5 | 217.4 to 230.2 | 647 to 719 |
| recycle | uet-htsim | 188.6 to 188.9 | 202.4 to 203.8 | 203.6 to 207.8 | 212 to 257 |
| | margay | 188.9 | 201.5 to 202.6 | 205.0 to 209.0 | 224 to 286 |
| REPS | uet-htsim | 190.2 to 190.7 | 203.8 to 204.8 | 207.0 to 211.4 | 225 to 281 |
| | margay | 190.4 to 190.5 | 203.6 to 205.2 | 206.5 to 212.5 | 256 to 322 |

Oblivious goes round all entropy values whatever happens to them. Bitmap leaves out those that came back with ECN marks or losses. Recycle takes those whose packets came back clean first, and with none at hand does as bitmap. REPS keeps the last eight clean ones, uses each once, and holds on to them after a loss that a timeout found.

The medians agree within 0.3% and the order of the schemes is the same. What a scheme learns from feedback makes the 99th percentile 16% to 21% shorter than without. uet-htsim calls recycle `mixed`.

## RCCC

The table gives the same for RCCC alone. In the last case two flows of 250 kB join one of 2 MB to the same host after 40 µs.

| Flows | Simulator | Median FCT | Last FCT | Sent again |
| --- | --- | --- | --- | --- |
| One | uet-htsim | 177.4 | 177.4 | 0 |
| | margay | 177.4 | 177.4 | 0 |
| 2 to 1 | uet-htsim | 337.7 to 338.7 | 338.7 | 5 |
| | margay | 338.3 to 338.6 | 338.7 | 3 to 4 |
| 15 to 1 | uet-htsim | 2,454 to 2,459 | 2,464 to 2,465 | 761 to 765 |
| | margay | 2,455 to 2,459 | 2,465 to 2,467 | 764 to 768 |
| 127 to 1 | uet-htsim | 20,811 to 20,819 | 20,887 to 20,892 | 6,187 to 6,258 |
| | margay | 20,814 to 20,820 | 20,995 to 21,012 | 6,425 to 6,518 |
| Permutation of 16 hosts | uet-htsim | 190.7 to 192.6 | 194.4 to 203.1 | 0 to 2 |
| | margay | 189.1 to 194.1 | 192.1 to 198.6 | 0 to 5 |
| Permutation of 128 | uet-htsim | 194.6 to 195.9 | 203.2 to 207.1 | 108 to 167 |
| | margay | 193.3 to 194.9 | 201.5 to 204.0 | 102 to 209 |
| Permutation of 1,024 | uet-htsim | 195.8 to 196.2 | 203.8 to 207.3 | 1,386 to 1,671 |
| | margay | 194.9 to 195.9 | 205.0 to 208.4 | 1,143 to 1,753 |
| 3 to 1, two of them with 9 other receivers each | uet-htsim | 1,633 | 1,638 | 0 |
| | margay | 1,633 | 1,637 | 0 |
| 2 to 1, joining one | uet-htsim | 142.9 to 149.5 | 217.1 | 48 to 49 |
| | margay | 130.4 to 142.4 | 217.2 | 47 to 48 |

In the incast of 127, RCCC sends a twelfth of the packets again that NSCC does, because after its first window a sender sends nothing that the receiver did not ask for. Inside the fabric it is the other way round. In the permutation of 1,024 every receiver asks for 99% of its link, nothing slows a sender down when queues build on the way, and RCCC alone sends more than a thousand packets again where NSCC sends 1 to 20. With both, the standard's recommendation, the permutation sends 0 to 11 again in uet-htsim and 4 to 18 in margay. The last flow of the incast then ends at 20,889 to 20,893 µs and at 21,072 to 21,097.

## Flow control on long cables

The standard has credit-based flow control (CBFC) beside PFC, and says what a cable longer than expected does to each (Section 5.2.2): with PFC buffers overflow, and with CBFC the link is underused. `examples/ue_1_1_cbfc.rs` shows both. Eight hosts are on one switch at 800 Gb/s, whose shared buffer has 256 kB for each port. With PFC 144 kB of them are for what still arrives after a pause, enough for 100 m of cable. With CBFC all of them are credits.

The table shows the share of the link that one sender gets, and the packets dropped in 5 ms when seven hosts send to one.

| Cable | One sender, PFC | One sender, CBFC | Dropped of seven, PFC | Dropped of seven, CBFC |
| --- | --- | --- | --- | --- |
| 2 to 150 m | 100% | 100% | 0 | 0 |
| 200 m | 100% | 100% | 22 | 0 |
| 300 m | 100% | 73.7% | 113,593 | 0 |
| 500 m | 100% | 45.8% | 174,204 | 0 |

The shares are what the credits last for. At 500 m a packet of 4,160 bytes is at the switch after 2,792 ns, and its credits are back 2,500 ns later. The credits are enough for 58 packets, which take 2,424 ns on the wire, 45.8% of that loop. `tests/cbfc.rs` holds margay to such arithmetic to the picosecond, and to a second model of one link for packets of random size.

## Differences

- With RCCC the standard has no rule for when a sender asks for an ACK. In the incast of 127 a sender has its turn every 168 µs, and its last packets wait for an ACK until more bytes have arrived, which is after the RTO of 101 µs. By the text alone margay had 30,921 timeouts of packets that had arrived, and the last flow ended at 31.3 ms. uet-htsim asks for an ACK with the packet that spends the last credit, and margay does so too.
- What is left of the difference in that case are 85 to 158 timeouts, of packets that arrived just before others were trimmed. uet-htsim first asks whether such a packet has arrived, and margay sends it again.
- The standard and its simulator differ in one rule that matters here. An ACK for a packet that was sent again more than once has no valid RTT. The standard then leaves the window as it is (Section 3.6.13.5), and uet-htsim goes on with the average delay. The table has uet-htsim's rule on both sides. With the standard's, margay sends 5% more packets again in the incast of 127, 76,099 and 76,169 with two seeds.
- margay sends 2% to 6% more packets again in the incast of 15 under NSCC. The two flows that join another under RCCC end 8% sooner in margay on average. Neither is traced.
- In one run of four of the incast of 127 a packet waited for its RTO. We traced such a packet in another incast. NACKs had cut the window to one packet after it left, so nothing more could leave. It had not asked for an ACK, and too few bytes had arrived to cause one. The standard has no rule for this case.
- Five rules in which margay differs on purpose are in the notes of the preset ([uet-htsim-65ea315](../../src/model/presets/uet-htsim-65ea315.md)).
- Not compared: several planes, which this commit of uet-htsim refuses, and RCCC's credit rate that changes, which margay does not have.

## Time taken

The table shows wall time for the whole program on the machine of [performance.md](../../docs/performance.md), one thread each, the best of three runs.

| Flows | Control | uet-htsim | margay | Ratio |
| --- | --- | --- | --- | --- |
| Permutation of 1,024 | NSCC | 10,296 ms | 1,692 ms | 6.1 |
| | RCCC | 14,540 ms | 1,676 ms | 8.7 |
| 127 to 1 | NSCC | 697 ms | 191 ms | 3.6 |
| | RCCC | 262 ms | 109 ms | 2.4 |

On two threads margay takes 704 ms and 731 ms for the permutation.

## To run it again

```console
$ htsim_uec -tm connection_matrices/incast.cm -sender_cc_only -end 30000 -seed 1
$ cargo run --release --features mimalloc --example ue_1_1 -- 4 incast.cm seed=1
$ cargo run --release --features mimalloc --example ue_1_1 -- 4 incast.cm seed=1 cc=rccc
$ cargo run --release --features mimalloc --example ue_1_1 -- 8 perm_128n_128c_2MB.cm seed=1 spraying=oblivious
$ cargo run --release --features mimalloc --example ue_1_1 -- 4 incast.cm seed=1 trim=0 reordering=18
$ cargo run --release --features mimalloc --example ue_1_1 -- 16 perm_1024n_1024c_0u_2000000b.cm seed=1 spraying=reps evs=128 ack=4000 slow=8
```

The first argument is the number of ports of a switch: 4, 8 and 16 give 16, 128 and 1,024 hosts.

```console
$ cargo run --release --features mimalloc --example ue_1_1_cbfc
```
