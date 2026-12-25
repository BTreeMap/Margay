# Reproductions

Each section takes results that were obtained on another simulator and gives margay's beside them. [roadmap.md](roadmap.md) sets the bar at 30 to 50 papers. Two are here, and the last section lists the next.

## NDP

[NDP](https://doi.org/10.1145/3098822.3098825) (Handley et al., SIGCOMM 2017) cuts a packet to its header when a queue is full, sends every packet of a flow on a different path, and lets the receiver pace the sender with pulls. Its authors evaluated it in htsim. On the same flows margay and htsim agree to 0.5% on the median, the 99th percentile and the last completion time, and to 3% on the number of packets sent again. margay takes a seventh to a quarter of the time.

### What was run

htsim is [csg-htsim](https://github.com/Broadcom/csg-htsim) at commit `841d9e7`, built with its Makefile, run as `htsim_ndp -strat perm`. margay is `examples/ndp.rs`, which reads htsim's connection matrices and prints the same lines. The model is `src/model/ndp.rs`, written from htsim's `ndp.cpp`.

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

One difference was found by this comparison and removed. A port in margay did not count the frame on the wire against the limit of its queue, and htsim does. With queues of 8 packets margay then trimmed a third fewer packets than htsim. A port now counts that frame until its last bit has left.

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
$ cargo run --release --example ndp -- 12 perm.cm seed=1
$ cargo run --release --example ndp -- 12 perm.cm seed=1 gbps=10 queue=8 window=30
```

Both print one line per flow with the time its last acknowledgement arrived, in microseconds. With `threads=2` margay runs in parts on two threads and prints the same lines.

## DCTCP

[DCTCP](https://doi.org/10.1145/1851275.1851192) (Alizadeh et al., SIGCOMM 2010) has switches mark packets when a queue is longer than a threshold, and senders shrink their windows by half the share of packets marked. Section 3.3 of the paper predicts the queue of N long flows by analysis and checks the prediction in ns-2 (Figure 12). margay's queue agrees with the analysis to one packet on the maximum for 2, 10 and 40 flows. For 2 and 10 flows its swing is within 3 packets and its period within 4%. On the paper's testbed with two bottlenecks margay gives each group of senders the measured throughput to within 2.4%, with one exception that ns-3 shares and that the section on it traces to the least window a sender keeps. ns-3.49 on the scenario of the analysis peaks within two packets of margay when margay's sender follows the rules of ns-3's, which are Linux's and not the paper's. For 10 flows the swing is then two packets apart and the period 2.4%. For 2 and 40 flows the periods are 5% and 6% apart. One simulated second takes ns-3 46 to 59 times as long as margay.

### What was run

margay is `examples/dctcp.rs`. The model is `src/model/tcp.rs`: NewReno with DCTCP's use of marks, written from RFC 5681, RFC 6582, RFC 6298 and the paper.

The scenario is the paper's. N senders and one receiver hang off one switch on links of 10 Gb/s. The cables are cut so that a packet and its acknowledgement take 100 µs with nothing queued. Packets are 1,500 bytes. The switch marks a packet that finds more than K = 40 packets in the queue toward the receiver, and the gain is 1/16. Flows start 7 µs apart and never end. The queue is read once for every packet the link can carry, from 50 ms to 150 ms.

The analysis gives three numbers, with C × RTT the 83.3 packets a round trip carries: the queue peaks at K + N packets, it swings by ½√(2N(C × RTT + K)) packets, and it repeats every ½√(2(C × RTT + K)/N) round trips.

### Results

The table gives each number from the analysis and from margay. The swing in margay is from the 1st to the 99th percentile of the queue. The period is the time between two cuts of one flow, in round trips of 100 µs plus the mean time a packet spends in the queue.

| Flows | Most queued: analysis | margay | Swing: analysis | margay | Period: analysis | margay |
| --- | --- | --- | --- | --- | --- | --- |
| 2 | 42 | 43 | 11.1 | 9 | 5.55 | 5.38 |
| 10 | 50 | 51 | 24.8 | 24 | 2.48 | 2.48 |
| 40 | 80 | 81 | 49.7 | 53 | 1.24 | 1.43 |

No packet is dropped in any of the three, and the queue never empties, so the link stays full.

The paper says of its ns-2 runs that the analysis predicts them well, best below 10 flows, and that at 40 flows the queue varies less than predicted because the flows fall out of step. In margay the queue at 40 flows varies 7% more than predicted and repeats 15% more slowly. A window is three packets there. We have not run ns-2, so we cannot say how far margay is from it at 40 flows.

### ns-3 on the same scenario

ns-3 is release 3.49. `reproductions/dctcp/ns-3.cc` builds the scenario from ns-3's own parts: point-to-point links, a RED queue with one threshold and no averaging, `TcpDctcp`, and a `BulkSendApplication` for each flow. Every packet is acknowledged, timestamps are off so that a packet is 1,500 bytes, and the rest of TCP is as ns-3 ships it. The queue is read at the same instants as margay's.

ns-3 was run in two ways. As it ships, a sender brings its window down over the round trip after a cut (proportional rate reduction, RFC 6937) and does not grow it in that round trip. With `--prr=0` it cuts at once and still does not grow it. Linux does what ns-3 ships ([`tcp_cong_control` and `tcp_cwnd_reduction`](https://github.com/torvalds/linux/blob/v6.18/net/ipv4/tcp_input.c) in v6.18). The paper's sender cuts at once and grows its window with every acknowledgement.

margay has all three as the field `shrink` of its DCTCP numbers. The preset `dctcp-2010` cuts at once, and `linux-6.18` brings the window down as Linux's code does, starts from a share of all marks, and keeps two segments. The middle sender is `dctcp-2010` with the window held, which is ns-3 cutting at once.

The table shows the same three quantities for the five runs. Rows that follow the same rules are next to each other.

| Flows | Sender | Most queued | Swing | Period |
| --- | --- | --- | --- | --- |
| 2 | margay, `dctcp-2010` | 43 | 9 | 5.38 |
| | margay, window held | 43 | 9 | 5.91 |
| | ns-3, cut at once | 42 | 10 | 5.92 |
| | margay, `linux-6.18` | 43 | 15 | 4.73 |
| | ns-3 as it ships | 43 | 17 | 4.98 |
| 10 | margay, `dctcp-2010` | 51 | 24 | 2.48 |
| | margay, window held | 51 | 29 | 3.08 |
| | ns-3, cut at once | 51 | 28 | 3.04 |
| | margay, `linux-6.18` | 51 | 32 | 2.93 |
| | ns-3 as it ships | 50 | 34 | 2.86 |
| 40 | margay, `dctcp-2010` | 81 | 53 | 1.43 |
| | margay, window held | 78 | 61 | 1.93 |
| | ns-3, cut at once | 82 | 74 | 1.96 |
| | margay, `linux-6.18` | 81 | 77 | 2.04 |
| | ns-3 as it ships | 82 | 76 | 1.92 |

With a window cut at once and held, the two simulators agree for 2 and 10 flows: one packet apart on the maximum, one on the swing, and 1.3% on the period.

Holding the window is worth half a round trip a cut. It adds 0.50 to 0.60 round trips to the time between two cuts in margay, and ns-3 cutting at once is 0.53 to 0.56 above the paper's sender in margay. The paper's analysis has no such rule, so the paper's sender is the row that matches the analysis.

Bringing the window down over a round trip cuts it twice where the paper's sender cuts it once. The queue stays above the threshold for longer, and the marks that keep arriving start a second reduction as the first ends. In a trace of one flow of two in ns-3, a window went from 65.8 packets to 58.8 in two reductions in a row, where one cut by half the share marked, 5.2% then, would have left 62.4. margay's `linux-6.18` does the same. Its queue swings by 15 packets and ns-3's by 17, where the analysis gives 11.1. With these rules the two agree for 10 flows to one packet on the maximum, two on the swing and 2.4% on the period. For 2 and 40 flows their periods are 5% and 6% apart, which is not traced. We did not run Linux.

At 40 flows a window is about three packets, and the models round differently there. ns-3 sets no least window after a cut for marks, where margay stops at one packet or at Linux's two. ns-3 adds a packet once it has counted as many acknowledgements as the window has whole packets, where margay adds a fraction with each acknowledgement, as RFC 5681 has it. With both of ns-3's rules copied into the held sender for one experiment, its three numbers moved from 78, 61 and 1.93 to 82, 66 and 1.81, against 82, 74 and 1.96 for ns-3 cutting at once. The experiment is not in the code, and the rest of that difference is not traced. Three senders in ns-3 also entered loss recovery in that run though no packet was dropped.

### Time taken

The table shows the wall time of one simulated second, in which the link carries 833,000 packets. Both simulators ran on one thread on the machine of [performance.md](performance.md), in turn, three times each, and the fastest run is given. ns-3 is built with `-O3 -march=native` and without logging or assertions, margay with `cargo build --release`.

| Flows | ns-3.49 | margay | Ratio |
| --- | --- | --- | --- |
| 2 | 9.95 s | 0.217 s | 46 |
| 40 | 14.21 s | 0.241 s | 59 |

ns-3 runs 11.7 million events for the second, at 0.9 to 1.2 µs each. margay runs 4.5 million, at 48 to 54 ns each. The two do different work for a packet. ns-3 writes real headers into a buffer of bytes and passes them through an IP layer, a socket with its buffers and an application, which lets it write capture files and exchange packets with real hosts. margay passes a typed value from handler to handler, and its TCP is the rules of a sender and a receiver. A packet and its acknowledgement cross two links each. Counted as four packet-hops, a packet-hop costs 3.0 to 4.3 µs in ns-3 and 65 to 72 ns in margay. The ratio is for this scenario on this machine.

### Two bottlenecks

Section 4.1 of the paper measures DCTCP on a testbed where some flows cross two bottlenecks (its Figure 17). margay gives each of the three groups of senders the measured throughput to within 2.4%, except when its senders keep only one segment while receivers answer every second packet. ns-3's example for this figure gives the group that crosses both bottlenecks less than half of what was measured.

Two switches are joined by 10 Gb/s and every host has 1 Gb/s. Ten senders at the first switch (S1) and ten at the second (S3) send to one receiver at the second. Twenty more at the first (S2) each send to a receiver of their own at the second. The line between the switches and the line to the one receiver are both asked for more than they carry, and the flows of S1 cross both. Switches mark above 20 packets at 1 Gb/s and above 65 at 10 Gb/s, as the paper sets them. The paper does not give its cables, and margay takes 10 µs a link from ns-3's example. The 40 flows start over the first second.

The table gives megabits a second on the wire from one sender, averaged over its group, in the fifth second. ns-3 reports the bytes its applications receive. Its numbers are scaled by 1502/1448 here, the frame over its payload. The testbed's receivers answered every second packet, and so do ns-3's unless a row says otherwise. In margay's rows that say so, a lone packet is answered after 200 ms and a sender waits 1 s at least, which are ns-3's timers.

| Run | S1, across both | S3, across one | S2 |
| --- | --- | --- | --- |
| Paper, testbed | 46 | 54 | about 475 |
| margay, `dctcp-2010`, every packet answered | 44.9 | 55.1 | 477.6 |
| margay, `linux-6.18`, every packet answered | 45.2 | 54.8 | 477.4 |
| margay, `linux-6.18`, every second packet answered | 45.3 | 54.7 | 477.3 |
| margay, `dctcp-2010`, every second packet answered | 0.1 | 99.9 | 499.9 |
| margay, `dctcp-2010` keeping two segments, every second packet answered | 44.9 | 55.1 | 477.6 |
| ns-3.49, its example unchanged | 21.7 | 78.3 | 489.0 |
| ns-3.49, with a device queue of one packet | 7.1 | 92.9 | 496.3 |
| ns-3.49, and the paper's thresholds | 0.5 | 99.5 | 499.6 |
| ns-3.49, and every packet answered | 37.8 | 62.2 | 480.9 |

A window is one or two packets here. The round trip of an S3 flow holds 5.4 packets with nothing queued, so the 20 flows to the one receiver share about 25 packets at the threshold. A sender with one packet out gets no answer until the receiver's timer ends, so the result depends on the least window a sender keeps.

The field `least` is the number of segments a sender keeps when marks cut its window. The paper gives none, so `dctcp-2010` has one, and `linux-6.18` has Linux's two (`dctcp_ssthresh`). With every second packet answered, the paper's sender leaves S1 with 0.1 Mb/s at ns-3's timers, 1.4 with a wait of 40 ms and a patience of 200 ms, and 11.5 with 1 ms and 10 ms. Linux's gives 45.3 at all three, and the paper's sender keeping two segments gives 44.9. So the least window alone decides it in margay, and the testbed's numbers are those of a sender that keeps two.

ns-3's example is `examples/tcp/dctcp-example.cc`. Its header gives 23, 74 and 471 Mb/s as its results before scaling, and says that the paper's could likely be reached by tuning the thresholds of its RED queues. It marks at random between 20 and 60 packets at 1 Gb/s and between 50 and 150 at 10 Gb/s, where the paper has one threshold. A network device in ns-3 also has a queue of 100 packets of its own below the RED queue, which RED does not count, so its queues are longer than its thresholds say.

The three changed rows take the example toward the paper's setting one step at a time. With the device queue at one packet, and then with the paper's thresholds, the senders of S1 get almost nothing, as margay's do when they keep one segment. With an answer for every packet they get 37.8 Mb/s.

In ns-3 a least window of two segments is not enough. `TcpDctcp` sets no least window after a cut for marks, and a subclass that keeps its threshold at two segments, run with the paper's thresholds and every second packet answered, still gives S1 1.3 Mb/s. A trace of one of its senders shows why. It sent two segments together, and both were answered 200.6 ms later, by the receiver's timer of 200 ms. When the mark changes between the two segments of a pair, ns-3's receiver sends an acknowledgement for what came before (`TcpDctcp::CeState0to1`), which in the trace covered neither segment, and sending any acknowledgement clears the count of segments that wait for one (`TcpSocketBase::SendEmptyPacket`). The pair then waits for a third segment, which a window of two cannot send. This is our reading of the two functions and of one trace, and ns-3's authors have not seen it. margay's receiver answers the segment it holds with that segment's own mark and holds the new one, so the answer lets the next segment out.

On the machine of [performance.md](performance.md), ns-3's example takes 177 s for the five simulated seconds and margay's takes 2.0 s. The two are not the same model, as the table shows.

### Repeating a run

ns-3's manual says that with its fixed default seed "each run of the program will yield identical results", and that events scheduled for the same time run in the order they were scheduled. Two runs of the program printed the same line here. margay states more and tests it: a run gives the same digest on the sequential executor and on the parallel one with any number of threads, on x86-64 and on ARM64. ns-3.49 has no executor on several threads in its tree. Its distributed executor runs over MPI, and we did not find in its documentation whether a distributed run gives the result of a sequential one.

### Differences

- The model acknowledges every packet unless `delayed` is set. Then a receiver answers every second packet, and the one it holds when the mark of the next differs, as the paper's does. The analysis and the comparison with ns-3 on one link were run with every packet answered in both simulators.
- The model has no handshake, no receive window and no selective acknowledgement.
- `linux-6.18` is written from Linux's `tcp_cwnd_reduction` and `dctcp_ssthresh`, in bytes where Linux counts packets. It was compared with ns-3 and not with Linux.
- The share of marked packets is kept as an integer in parts of 2²⁰, so that a run gives the same digest on every machine.
- The paper gives the share of marks no first value. `dctcp-2010` starts from none, so its first cut changes nothing, and `linux-6.18` and ns-3 start from all (`dctcp_alpha_on_init`, `DctcpAlphaOnInit`). Every number here is taken long after the start, and the start still moves the period of two flows by 2%: the flows keep the step they fell into. For short flows the start will matter more.
- A frame in ns-3 has 2 bytes of PPP header more. Its links are set 1502/1500 faster, so that a packet takes 1.2 µs in both.
- Section 4 of the paper is measured on a testbed of 45 servers with traffic from a production cluster. It is not reproduced: margay has no generator for that traffic yet.
- ns-2, which the paper used, was not built here. htsim has a DCTCP sender, but its queue marks a packet as it leaves, where the paper marks it as it arrives, and none of its built programs use it.

### To run it again

```console
$ cargo run --release --example dctcp
$ cargo run --release --example dctcp -- 40 1
$ cargo run --release --example dctcp_multihop
$ cargo run --release --example dctcp_multihop -- 200 1000
```

The first prints margay's three rows for each number of flows. The second times 40 flows for one simulated second. The third prints the rows of the two bottlenecks, and the fourth prints them with every second packet answered: the wait for a lone packet and the least patience of a sender, in milliseconds. Both print a row for each of three senders. Tests check both in release builds. The tests in `tests/tcp.rs` check the first two rows of the first table on every run of CI, each way to shrink a window against what it does in the round trip after a cut, and the loss recovery of the model against arithmetic done by hand.

ns-3 needs its libraries built first, and the program is then compiled against them:

```console
$ git clone --depth 1 --branch ns-3.49 https://github.com/nsnam/ns-3-dev-git ns-3
$ cmake -S ns-3 -B ns-3/cmake-cache -G Ninja -DCMAKE_BUILD_TYPE=release -DNS3_NATIVE_OPTIMIZATIONS=ON \
    -DNS3_ENABLED_MODULES="core;network;internet;point-to-point;traffic-control;applications"
$ ninja -C ns-3/cmake-cache
$ g++ -O3 -DNDEBUG -std=c++23 -march=native -I ns-3/build/include reproductions/dctcp/ns-3.cc -o dctcp-ns3 \
    -L ns-3/build/lib -Wl,-rpath,$PWD/ns-3/build/lib $(ls ns-3/build/lib | sed -n 's/^lib\(ns3.*\)\.so$/-l\1/p')
$ ./dctcp-ns3 --flows=2
$ ./dctcp-ns3 --flows=2 --prr=0
$ ./dctcp-ns3 --flows=40 --time=1
```

The second run cuts at once, and the third times one simulated second. ns-3's example for the two bottlenecks compiles the same way from `ns-3/examples/tcp/dctcp-example.cc` and takes no arguments. The three changed rows edit a copy of it: `ns3::DropTailQueue<Packet>::MaxSize` becomes `1p`, then both thresholds of every RED queue become 19 packets at 1 Gb/s and 64 at 10 Gb/s, then `ns3::TcpSocket::DelAckCount` becomes 1. The thresholds are one below the paper's because the device queue holds a packet that RED does not count, as in `ns-3.cc`.

## Next

The table lists results chosen for reproduction, with what each paper says about its own simulations. Each row was read from the paper or the page named.

| Paper | Simulator of its authors | Simulated network | Claim to reproduce |
| --- | --- | --- | --- |
| [pFabric](https://people.csail.mit.edu/alizadeh/papers/pfabric-sigcomm13.pdf), SIGCOMM 2013 | ns-2 | 144 hosts, 9 leaf and 4 spine switches, 10 Gb/s to hosts and 40 Gb/s between switches; flows from the web search and data mining size distributions, arriving as a Poisson process | Average completion time within 0.7% to 17.8% of an ideal scheduler for web search and 1.7% to 10.6% for data mining, at loads from 10% to 80% |
| [Homa](https://doi.org/10.1145/3230543.3230564), SIGCOMM 2018 | OMNeT++ | 144 hosts in 9 racks, 10 Gb/s and 40 Gb/s, 250 ns inside a switch; five workloads, among them the web search of the DCTCP paper | At 80% load the 99th percentile slowdown of the shorter half of messages is at most 2.2 |
| [HPCC](https://liyuliang001.github.io/projects/hpcc/index.html), SIGCOMM 2019 | ns-3, [published](https://github.com/alibaba-edu/High-Precision-Congestion-Control) | Web search and Hadoop flows at 30%, 50% and 70% load, against DCQCN and TIMELY | Completion times up to 95% shorter than with DCQCN, as its project page sums up |
| [PowerTCP](https://www.usenix.org/conference/nsdi22/presentation/addanki), NSDI 2022 | ns-3, [published](https://github.com/inet-tub/ns3-datacenter) | Against DCQCN, TIMELY and HPCC at 60% load | Tail completion times of short flows 80% lower than DCQCN and TIMELY and 33% lower than HPCC |

pFabric comes first: Homa uses its network, compares against it, and shares its web search workload. Its network, the two size distributions and Poisson arrivals are written ([workloads.md](workloads.md)). It still needs a queue that serves and drops by a priority carried in the packet, its sender, completion times by flow size, and the ideal scheduler its results are measured against.
