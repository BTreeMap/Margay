# Performance

margay is 1.4x to 32x faster than htsim and 33x to 209x faster than ns-3 on the same flows. On a leaf-spine fabric at 800 Gb/s it takes 35 ns per packet-hop, one packet transmitted on one link, with 256 hosts and 65 ns with 100,000 hosts on 1 thread. On 2 threads it takes 19 and 47 ns. A program written by hand for this one fabric takes 12 to 25 ns. A permutation of 101,306 hosts that send 500 kB each with Ultra Ethernet takes 14.0 s on 1 thread.

## Method

The machine is a cloud VM with 2 cores (Intel Xeon, 2.3 GHz, 48 KiB of L1 data cache and 2 MiB of L2 per core). margay is built with Rust 1.100.1, link-time optimization and mimalloc 3.7.3, as the [README](../README.md#installation) shows. Other simulators run as their authors ship them.

Run times on this VM vary by 10% to 50%. Interference only adds time, so we report the minimum of 3 runs. Times that are to be compared come from one session: all rows of margay's own tables, and the 2 times of a row in the table of other simulators. In the longer scenarios the other simulator runs once. To compare 2 builds of margay we run the benchmarks `clos` and `ndp` of both in turn and compare medians (`benches/turns.sh`), or count instructions and cache misses with Cachegrind (`benches/count.sh`).

## Beside other simulators

The table shows the largest scenario of each reproduction. Both simulators run the same flows on 1 thread, and the time is wall-clock time of the whole program. The last column is the range of the speedup over all scenarios that we timed.

| Reproduction | Scenario | Simulator | Time | margay | Speedup | Range |
| --- | --- | --- | --- | --- | --- | --- |
| [Ultra Ethernet](../reproductions/ue-1.1/README.md) | permutation of 1,024 hosts, 2 MB each | uet-htsim | 9.1 s | 0.32 s | 28x | 3.5x to 32x |
| [NDP](../reproductions/ndp-2017/README.md) | permutation of 432 hosts, 20 MB each | htsim | 8.9 s | 0.83 s | 11x | 7.3x to 11x |
| [Swift](../reproductions/swift-2020/README.md) | permutation of 1,024 hosts, 2 MB each | htsim | 4.3 s | 0.35 s | 12x | 3.4x to 28x |
| [MPTCP](../reproductions/mptcp-2011/README.md) | permutation of 128 hosts, 8 subflows each | htsim | 21.5 s | 15.5 s | 1.4x | 1.4x to 1.5x |
| [Opera](../reproductions/opera-2020/README.md) | 648 hosts at 10% load for 100 ms | opera-sim, from htsim | 84.9 s | 24.4 s | 3.5x | 3.5x to 14x |
| [pFabric](../reproductions/pfabric-2013/README.md) | 144 hosts at 80% load for 200 ms | ns-2.35 | 356 s | 13.2 s | 27x | 27x |
| [PIAS](../reproductions/pias-2015/README.md) | 144 hosts at 80% load for 100 ms | ns-2.35 | 202 s | 4.6 s | 44x | 44x |
| [pHost](../reproductions/phost-2015/README.md) | 144 hosts at 60% load for 100 ms | YAPS | 21.7 s | 5.2 s | 4.2x | 3.9x to 4.2x |
| [dcPIM](../reproductions/dcpim-2022/README.md) | 144 hosts at 60% load for 10 ms | the authors' own, from YAPS | 36.0 s | 3.7 s | 9.8x | 9.8x |
| [ExpressPass](../reproductions/expresspass-2017/README.md) | 192 hosts at 60% load for 100 ms | ns-2.35 | 25.9 s | 2.1 s | 12x | 12x |
| [Router buffers](../reproductions/appenzeller-2004/README.md) | 400 TCP flows for 400 s at 155 Mb/s | ns-2.35 | 11.6 s | 1.6 s | 7.2x | 6.5x to 7.2x |
| [HPCC](../reproductions/hpcc-2019/README.md) | 320 hosts at 50% load for 2 ms | ns-3 | 107 s | 2.5 s | 42x | 42x to 70x |
| [IRN](../reproductions/irn-2018/README.md) | 128 hosts at 40% load for 2 ms | ns-3 | 17.6 s | 0.40 s | 45x | 45x to 49x |
| [ConWeave](../reproductions/conweave-2023/README.md) | 128 hosts at 80% load for 5 ms | ns-3 | 147 s | 4.0 s | 37x | 33x to 63x |
| [Reverie](../reproductions/reverie-2024/README.md) | 256 hosts at 60% load for 50 ms | ns-3 | 289 s | 5.9 s | 49x | 49x |
| [BFC](../reproductions/bfc-2022/README.md) | 128 hosts at 60% load for 4 ms | ns-3 | 106 s | 2.0 s | 52x | 41x to 56x |
| [ABM](../reproductions/abm-2022/README.md) | 64 hosts at 40% load for 300 ms | ns-3 | 139 s | 1.1 s | 131x | 131x to 152x |
| [CONGA](../reproductions/conga-2014/README.md) | 32 hosts at 70% load for 300 ms | ns-3 | 125 s | 2.3 s | 54x | 49x to 54x |
| [DCTCP](../reproductions/dctcp-2010/README.md) | 40 flows for 1 s at 10 Gb/s | ns-3.49 | 13.7 s | 0.13 s | 104x | 93x to 104x |
| [BBR](../reproductions/bbr-2016/README.md) | 1 flow for 60 s at 100 Mb/s, 0.01% loss | ns-3.49 | 20.5 s | 0.10 s | 209x | 95x to 209x |
| [ASTRA-sim](../bindings/README.md#astra-sim) | all-gather of 1 MB, 16 ranks | ns-3 | 7.0 s | 0.05 s | 150x | 141x to 165x |
| [Homa](../reproductions/homa-2018/README.md) | 144 hosts at 80% load for 50 ms, W5 | HomaSimulation, on OMNeT++ | 337 s | 3.7 s | 92x | 91x to 164x |

htsim is the closest to margay in what it does for a packet, except that its TCP returns ACKs to the sender without the network, so margay simulates more packets in the runs of MPTCP. ns-3 does more: it writes real headers into byte buffers and passes them through an IP layer and a socket, so it can write capture files and talk to real hosts.

The range leaves out 2 extreme cases. At 1% loss the run of BBR takes 471 s in ns-3 and 0.10 s in margay, because `TcpTxBuffer` of ns-3 searches the list of all segments in flight for every segment it sends. And our ns-2 script for [TCP incast](../reproductions/vasudevan-2009/README.md) spends its time polling in Tcl.

On 2 threads the runs of Ultra Ethernet, NDP and Opera take 0.17 s, 0.44 s and 15.7 s.

## Network size

`cargo bench --features mimalloc --bench clos` simulates a leaf-spine fabric at 800 Gb/s with 2 m cables to hosts, 50 m cables between switches, 250 ns per switch, and hosts that act on a packet after 500 ns. Every host sends one flow to a host half the fabric away, at line rate, in packets of 4 KiB that are sprayed over all spines. Each run has 20 to 40 million packet-hops.

| Hosts | Switches | 1 thread, ns per packet-hop | 2 threads | `Sequential` |
| --- | --- | --- | --- | --- |
| 256 | 32 | 35 | 19 | 195 |
| 2,048 | 96 | 37 | 21 | 419 |
| 8,192 | 192 | 57 | 36 | 816 |
| 100,000 | 1,100 | 65 | 47 | 1,117 |

`Sequential` is the reference that tests compare with, a plain binary heap of all events.

Instructions per packet-hop do not grow with the network, but cache misses do ([below](#the-floor)), because each pass writes and reads the messages of the whole network once. The run with 8,192 hosts needs 265 MiB of memory on 1 thread and 229 MiB on 2, and that with 100,000 needs 2.2 GiB and 2.5 GiB.

The cost also depends on the lookahead, 770 ns here, because it decides how many packets a port handles per pass. If hosts act on a packet immediately, the lookahead is 270 ns, a port handles 6 packets per pass instead of 18, and 1 thread takes 9% to 29% longer.

### Ultra Ethernet

The table shows `examples/ue_1_1.rs` with NSCC on a three-tier fat tree at 100 Gb/s. Every host sends 500 kB to the host half the network away, so every packet crosses 6 links. The times are those of the whole program with its setup.

| Hosts | Switches | 1 thread | 2 threads | Memory on 1 thread |
| --- | --- | --- | --- | --- |
| 1,024 | 320 | 0.09 s | 0.05 s | 41 MiB |
| 8,192 | 1,280 | 1.1 s | 0.66 s | 249 MiB |
| 27,648 | 2,880 | 3.8 s | 2.4 s | 817 MiB |
| 65,536 | 5,120 | 8.8 s | 5.6 s | 1.8 GiB |
| 101,306 | 6,845 | 14.0 s | 8.9 s | 3.3 GiB |

uet-htsim takes 2.0 s and 113 MiB for the first row, and 31.7 s and 1.8 GiB for the second. We have measured up to 2 threads.

## The floor

How fast could a simulator be? `benches/floor.rs` is the same leaf-spine fabric written by hand, with arrays instead of a kernel, and without traits, trace or checksum. A port only has the time when it may send again and a FIFO of packets in flight. It delivers the last packet of every flow at the same picosecond as margay. The table shows what both need per packet-hop.

| Hosts | Program | Time, ns | Instructions | L1 misses | L2 misses |
| --- | --- | --- | --- | --- | --- |
| 256 | floor | 12 | 165 | 1.0 | 0.0 |
| 256 | margay | 35 | 452 | 3.3 | 1.8 |
| 2,048 | floor | 16 | 174 | 1.4 | 0.9 |
| 2,048 | margay | 37 | 453 | 4.3 | 2.2 |
| 8,192 | floor | 25 | 181 | 2.4 | 0.9 |
| 8,192 | margay | 57 | 450 | 4.4 | 2.2 |

margay takes 2.3x to 2.8x the time. Of its instructions the kernel executes 40%, the ports 27%, hosts and their transport 17%, and switches 13%. A port of margay looks up the class of a packet, compares the queue with thresholds and counts, where the floor has nothing to check. A packet is 48 bytes, and is copied into a queue if it has to wait and into the messages of the next node. The floor writes 24 bytes once.

## Short cycles

Passes only pay off if the lookahead is much longer than the time between the events of a node. `benches/relay.rs` is the opposite: a random graph in which every node forwards tokens on 8 edges with delays of 5 to 500 ns. With 1,000 nodes a node has 6 events per pass, and with 100,000 nodes 1 or none. On 1 thread `Parallel` is 2.0x to 4.7x faster than `Sequential`, where it is 5.6x to 17x faster on the leaf-spine fabric. A second thread gains little, because half of all tokens go from one thread to the other.

| Nodes | Pending events | 1 thread, ns per event | 2 threads | `Sequential` |
| --- | --- | --- | --- | --- |
| 1,000 | 100,000 | 58 | 61 | 273 |
| 100,000 | 1,000,000 | 523 | 494 | 1,047 |

Packet networks have no such cycles if switches run port by port. If switches share a buffer or run a program that forwards, the lookahead is the delay of one link, and the cost is in between. The run of Opera above is such a case.

## Long links

`benches/long.rs` connects 2 sites, each a switch with 16 hosts at 800 Gb/s, with one link and sends one flow at line rate. On a link of 1,000 km most packets are thousands of passes ahead of the far end. They wait in a timing wheel until they are about 60 passes away, which costs the difference between the rows.

| Link, km | Passes ahead | ns per packet-hop |
| --- | --- | --- |
| 0 | 0 | 28 |
| 1 | 6 | 26 |
| 10 | 64 | 32 |
| 100 | 649 | 37 |
| 1,000 | 6,493 | 43 |
