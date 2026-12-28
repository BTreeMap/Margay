# Performance

margay is 1.4x to 24x faster than htsim and 24x to 162x faster than ns-3 on the same flows. On a leaf-spine fabric at 800 Gb/s it takes 57 ns per packet-hop, one packet transmitted on one link, with 256 hosts and 124 ns with 100,000 hosts on 1 thread. On 2 threads it takes 32 and 65 ns. A program written by hand for this one fabric takes 12 to 18 ns.

## Method

The machine is a cloud VM with 2 cores (Intel Xeon, 2.3 GHz, 48 KiB of L1 data cache and 2 MiB of L2 per core). margay is built with Rust 1.100.1 and mimalloc 3.7.3. Other simulators run as their authors ship them.

Run times on this VM vary by 10% to 50%. Interference only adds time, so we report the minimum of 3 runs. Times that are to be compared come from one session: all rows of margay's own tables, and the 2 times of a row in the table of other simulators. In the longer scenarios the other simulator runs once. To compare 2 builds of margay we run the benchmarks `clos` and `ndp` of both in turn and compare medians (`benches/turns.sh`), or count instructions and cache misses with Cachegrind (`benches/count.sh`).

## Beside other simulators

The table shows the largest scenario of each reproduction. Both simulators run the same flows on 1 thread, and the time is wall-clock time of the whole program. The last column is the range of the speedup over all scenarios that we timed.

| Reproduction | Scenario | Simulator | Time | margay | Speedup | Range |
| --- | --- | --- | --- | --- | --- | --- |
| [Ultra Ethernet](../reproductions/ue-1.1/README.md) | permutation of 1,024 hosts, 2 MB each | uet-htsim | 9.3 s | 0.71 s | 13x | 2.5x to 13x |
| [NDP](../reproductions/ndp-2017/README.md) | permutation of 432 hosts, 20 MB each | htsim | 9.2 s | 1.78 s | 5.2x | 5.2x to 7.2x |
| [Swift](../reproductions/swift-2020/README.md) | permutation of 1,024 hosts, 2 MB each | htsim | 4.2 s | 0.69 s | 6.1x | 2.7x to 24x |
| [MPTCP](../reproductions/mptcp-2011/README.md) | permutation of 128 hosts, 8 subflows each | htsim | 23.5 s | 17.4 s | 1.4x | 1.4x to 1.6x |
| [Opera](../reproductions/opera-2020/README.md) | 648 hosts at 10% load for 100 ms | opera-sim, from htsim | 99 s | 32 s | 3.1x | 3.1x to 9.9x |
| [pFabric](../reproductions/pfabric-2013/README.md) | 144 hosts at 80% load for 200 ms | ns-2.35 | 350 s | 17.6 s | 20x | 20x |
| [PIAS](../reproductions/pias-2015/README.md) | 144 hosts at 80% load for 100 ms | ns-2.35 | 182 s | 5.9 s | 31x | 31x |
| [pHost](../reproductions/phost-2015/README.md) | 144 hosts at 60% load for 100 ms | YAPS | 21.9 s | 6.3 s | 3.5x | 3.3x to 3.5x |
| [dcPIM](../reproductions/dcpim-2022/README.md) | 144 hosts at 60% load for 10 ms | the authors' own, from YAPS | 36.1 s | 5.7 s | 6.3x | 6.3x |
| [ExpressPass](../reproductions/expresspass-2017/README.md) | 192 hosts at 60% load for 100 ms | ns-2.35 | 27.1 s | 2.7 s | 10x | 10x |
| [Router buffers](../reproductions/appenzeller-2004/README.md) | 400 TCP flows for 400 s at 155 Mb/s | ns-2.35 | 12.2 s | 2.5 s | 4.8x | 4.3x to 5.1x |
| [HPCC](../reproductions/hpcc-2019/README.md) | 320 hosts at 50% load for 2 ms | ns-3 | 141 s | 5.9 s | 24x | 24x to 35x |
| [IRN](../reproductions/irn-2018/README.md) | 128 hosts at 40% load for 2 ms | ns-3 | 22.3 s | 0.65 s | 34x | 34x to 40x |
| [ConWeave](../reproductions/conweave-2023/README.md) | 128 hosts at 80% load for 5 ms | ns-3 | 156 s | 5.0 s | 31x | 31x to 47x |
| [Reverie](../reproductions/reverie-2024/README.md) | 256 hosts at 60% load for 50 ms | ns-3 | 300 s | 7.3 s | 41x | 41x |
| [BFC](../reproductions/bfc-2022/README.md) | 128 hosts at 60% load for 4 ms | ns-3 | 120 s | 2.27 s | 53x | 37x to 53x |
| [ABM](../reproductions/abm-2022/README.md) | 64 hosts at 40% load for 300 ms | ns-3 | 125 s | 1.21 s | 103x | 103x to 115x |
| [CONGA](../reproductions/conga-2014/README.md) | 32 hosts at 70% load for 300 ms | ns-3 | 136 s | 2.7 s | 50x | 46x to 50x |
| [DCTCP](../reproductions/dctcp-2010/README.md) | 40 flows for 1 s at 10 Gb/s | ns-3.49 | 14.1 s | 0.20 s | 70x | 61x to 70x |
| [BBR](../reproductions/bbr-2016/README.md) | 1 flow for 60 s at 100 Mb/s, 0.01% loss | ns-3.49 | 22.4 s | 0.14 s | 162x | 65x to 162x |
| [ASTRA-sim](../bindings/README.md#astra-sim) | all-gather of 1 MB, 16 ranks | ns-3 | 7.0 s | 0.07 s | 102x | 102x to 134x |
| [Homa](../reproductions/homa-2018/README.md) | 144 hosts at 80% load for 50 ms, W5 | HomaSimulation, on OMNeT++ | 400 s | 3.9 s | 103x | 86x to 143x |

htsim is the closest to margay in what it does for a packet, except that its TCP returns ACKs to the sender without the network, so margay simulates more packets in the runs of MPTCP. ns-3 does more: it writes real headers into byte buffers and passes them through an IP layer and a socket, so it can write capture files and talk to real hosts.

The range leaves out 2 extreme cases. At 1% loss the run of BBR takes 629 s in ns-3 and 0.16 s in margay, because `TcpTxBuffer` of ns-3 searches the list of all segments in flight for every segment it sends. And our ns-2 script for [TCP incast](../reproductions/vasudevan-2009/README.md) spends its time polling in Tcl.

On 2 threads the first 2 rows take 0.40 s and 1.04 s. The run of Opera takes 34 s, as long as on 1, because its ToRs run a program that forwards ([short cycles](#short-cycles)).

## Network size

`cargo bench --features mimalloc --bench clos` simulates a leaf-spine fabric at 800 Gb/s with 2 m cables to hosts, 50 m cables between switches, 250 ns per switch, and hosts that act on a packet after 500 ns. Every host sends one flow to a host half the fabric away, at line rate, in packets of 4 KiB that are sprayed over all spines. Each run has 20 to 40 million packet-hops.

| Hosts | Switches | 1 thread, ns per packet-hop | 2 threads | `Sequential` |
| --- | --- | --- | --- | --- |
| 256 | 32 | 57 | 32 | 268 |
| 2,048 | 96 | 60 | 34 | 578 |
| 8,192 | 192 | 103 | 56 | 1,193 |
| 100,000 | 1,100 | 124 | 65 | 1,531 |

`Sequential` is the reference that tests compare with, a plain binary heap of all events.

Instructions per packet-hop do not grow with the network: about 790 from 256 to 8,192 hosts. Cache misses grow little, from 4.0 to 5.0 in L1 and from 2.7 to 3.2 in L2. We think that an L2 miss costs more in a larger network, because more of the state lies outside the L3 cache and the reach of the TLB. The run with 8,192 hosts needs 191 MiB of memory on 1 thread and 227 MiB on 2, and that with 100,000 needs 2.0 and 2.2 GiB.

The cost also depends on the lookahead, 770 ns here, because it decides how many packets a port handles per pass. If hosts act on a packet immediately, the lookahead is 270 ns, a port handles 6 packets per pass instead of 18, and 1 thread takes up to 10% longer.

At 124 ns per packet-hop a study of 100,000 endpoints that send 1 GB each, in packets of 4 KiB over 4 links, takes 3.4 core-hours for its 9.8 × 10^10 packet-hops. One simulated second of those endpoints at 800 Gb/s is 100 times as much. We have measured up to 2 threads.

## The floor

How fast could a simulator be? `benches/floor.rs` is the same leaf-spine fabric written by hand, with arrays instead of a kernel, and without traits, trace or checksum. A port only has the time when it may send again and a FIFO of packets in flight. It delivers the last packet of every flow at the same picosecond as margay.

| Hosts | Floor, ns | margay, ns | Ratio | Floor, instructions | margay, instructions |
| --- | --- | --- | --- | --- | --- |
| 256 | 12 | 57 | 4.8 | 166 | 793 |
| 2,048 | 15 | 60 | 3.9 | 174 | 781 |
| 8,192 | 18 | 103 | 5.9 | 180 | 787 |

We think that 3 things explain most of the distance:

- margay has data-dependent branches that the CPU predicts badly, mostly to choose between the next timer and the next message of a port and to sort messages by time.
- A packet in margay is 56 bytes and is copied into a queue and out again if it has to wait. The floor writes 24 bytes once.
- A packet-hop takes 1.7 events in margay and 1.25 in the floor, because a port sets a timer for every packet that waits.

## Short cycles

Passes only pay off if the lookahead is much longer than the time between the events of a node. `benches/relay.rs` is the opposite: a random graph in which every node forwards tokens on 8 edges with delays of 5 to 500 ns. A node then has 1 event per pass or none, and on 1 thread `Parallel` is 1.3x to 1.8x faster than `Sequential`, where it is 4.1x to 12x faster on the leaf-spine fabric.

| Nodes | Pending events | 1 thread, ns per event | 2 threads | `Sequential` |
| --- | --- | --- | --- | --- |
| 1,000 | 100,000 | 147 | 118 | 190 |
| 100,000 | 1,000,000 | 426 | 317 | 745 |

Packet networks have no such cycles if switches run port by port. If switches share a buffer or run a program that forwards, the lookahead is the delay of one link, and the cost is in between. The run of Opera above is such a case.

## Long links

`benches/long.rs` connects 2 sites, each a switch with 16 hosts at 800 Gb/s, with one link and sends one flow at line rate. On a link of 1,000 km most packets are thousands of passes ahead of the far end. They wait in a timing wheel until they are 16 passes away, which costs the difference between the rows.

| Link, km | Passes ahead | ns per packet-hop |
| --- | --- | --- |
| 0 | 0 | 31 |
| 1 | 6 | 33 |
| 10 | 64 | 48 |
| 100 | 649 | 52 |
| 1,000 | 6,493 | 56 |
