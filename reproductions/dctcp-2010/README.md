# DCTCP

[DCTCP](https://doi.org/10.1145/1851275.1851192) (Alizadeh et al., SIGCOMM 2010) has switches mark packets when a queue is longer than a threshold, and senders shrink their windows by half the share of packets marked. Section 3.3 of the paper predicts the queue of N long flows by analysis and checks the prediction in ns-2 (Figure 12). margay's queue agrees with the analysis to one packet on the maximum for 2, 10 and 40 flows. For 2 and 10 flows its swing is within 2 packets and its period within 4.1%. On the paper's testbed with two bottlenecks margay gives each group of senders the measured throughput to within 2.6%, with one exception that ns-3 shares and that the section on it traces to the minimum window a sender keeps. ns-3.49 on the scenario of the analysis is compared with margay under ns-3's own rules, which the preset `ns-3.49` holds. With 10 flows the two are at most one packet apart on the maximum, two on the swing and 0.4% on the period. With 2 and 40 flows their periods are 2% apart when a window is cut at once, and 7% to 8% apart as ns-3 ships. One simulated second takes ns-3 50 to 57 times as long as margay.

## What was run

margay is `examples/dctcp_2010.rs`. The model is `src/model/tcp.rs`: NewReno with DCTCP's use of marks, written from RFC 5681, RFC 6582, RFC 6298 and the paper. Every sender below is a preset.

The scenario is the paper's. N senders and one receiver attach to one switch on links of 10 Gb/s. The cables are cut so that a packet and its acknowledgement take 100 µs with nothing queued. Packets are 1,500 bytes. The switch marks a packet that finds more than K = 40 packets in the queue toward the receiver, and the gain is 1/16. Flows start 7 µs apart and never end. The queue is read once for every packet the link can carry, from 50 ms to 150 ms.

The analysis gives three numbers, with C × RTT the 83.3 packets a round trip carries: the queue peaks at K + N packets, it swings by ½√(2N(C × RTT + K)) packets, and it repeats every ½√(2(C × RTT + K)/N) round trips.

## Results

The table gives each number from the analysis and from margay. The swing in margay is from the 1st to the 99th percentile of the queue. The period is the time between two cuts of one flow, in round trips of 100 µs plus the mean time a packet spends in the queue.

| Flows | Most queued: analysis | margay | Swing: analysis | margay | Period: analysis | margay |
| --- | --- | --- | --- | --- | --- | --- |
| 2 | 42 | 43 | 11.1 | 10 | 5.55 | 5.32 |
| 10 | 50 | 51 | 24.8 | 23 | 2.48 | 2.49 |
| 40 | 80 | 81 | 49.7 | 43 | 1.24 | 1.44 |

No packet is dropped in any of the three, and the queue never empties, so the link stays full.

The paper says of its ns-2 runs that the analysis predicts them well, best below 10 flows, and that at 40 flows the queue varies less than predicted because the flows fall out of step. In margay the queue at 40 flows varies 13% less than predicted and repeats 16% more slowly. A window is three packets there. We have not run ns-2, so we cannot say how far margay is from it at 40 flows.

## ns-3 on the same scenario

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

At 40 flows a window is about three packets. ns-3 sets no minimum window after a cut for marks, where margay keeps one segment. With a window cut at once the queue swings by 61 packets in margay and by 74 in ns-3, which is not traced. Three senders in ns-3 also entered loss recovery in that run though no packet was dropped.

## Time taken

The table shows the wall time of one simulated second, in which the link carries 833,000 packets. Both simulators ran on one thread on the machine of [performance.md](../../docs/performance.md), in turn, three times each, and the fastest run is given. ns-3 is built by `reproductions/ns-3.sh`, with `-O3 -march=native` and without logging or assertions, margay with `cargo build --release`.

| Flows | ns-3.49 | margay | Ratio |
| --- | --- | --- | --- |
| 2 | 10.30 s | 0.206 s | 50 |
| 40 | 13.72 s | 0.242 s | 57 |

ns-3 runs 11.7 million events for the second, at 0.9 to 1.2 µs each. margay runs 4.4 to 4.5 million, at 46 to 55 ns each. The two do different work for a packet. ns-3 writes real headers into a buffer of bytes and passes them through an IP layer, a socket with its buffers and an application, which lets it write capture files and exchange packets with real hosts. margay passes a typed value from handler to handler, and its TCP is the rules of a sender and a receiver. A packet and its acknowledgement cross two links each. Counted as four packet-hops, a packet-hop costs 3.1 to 4.1 µs in ns-3 and 62 to 73 ns in margay. The ratio is for this scenario on this machine.

## Two bottlenecks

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

A window is one or two packets here. The round trip of an S3 flow holds 5.4 packets with nothing queued, so the 20 flows to the one receiver share about 25 packets at the threshold. A sender with one packet out gets no acknowledge until the receiver's timer ends, so the result depends on the minimum window a sender keeps.

The field `min_cwnd` is the number of segments a sender keeps when marks cut its window. The paper gives none, so `dctcp-2010` has one, and `linux-6.18` has Linux's two (`dctcp_ssthresh`). With every second packet acknowledged, the paper's sender leaves S1 with 0.1 Mb/s at ns-3's timers, 0.7 with a wait of 40 ms and a minimum RTO of 200 ms, and 11.6 with 1 ms and 10 ms. Linux's gives 45.3 at all three, and the paper's sender keeping two segments gives 44.9. So the minimum window alone decides it in margay, and the testbed's numbers are those of a sender that keeps two.

ns-3's example is `examples/tcp/dctcp-example.cc`. Its header gives 23, 74 and 471 Mb/s as its results before scaling, and says that the paper's could likely be reached by tuning the thresholds of its RED queues. It marks at random between 20 and 60 packets at 1 Gb/s and between 50 and 150 at 10 Gb/s, where the paper has one threshold. A network device in ns-3 also has a queue of 100 packets of its own below the RED queue, which RED does not count, so its queues are longer than its thresholds say.

The first three changed rows take the example toward the paper's setting one step at a time. With the device queue at one packet, and then with the paper's thresholds, the senders of S1 get almost nothing, as margay's do when they keep one segment. With an ACK for every packet they get 37.8 Mb/s.

In ns-3 a minimum window of two segments is not enough. `TcpDctcp` sets no minimum window after a cut for marks, and a subclass that keeps its threshold at two segments, run with the paper's thresholds and every second packet acknowledged, still gives S1 1.3 Mb/s: the last row. A trace of one of its senders shows why. It sent two segments together, and both were acknowledged 200.6 ms later, by the receiver's timer of 200 ms. When the mark changes between the two segments of a pair, ns-3's receiver sends an acknowledgement for what came before (`TcpDctcp::CeState0to1`), which in the trace covered neither segment, and sending any acknowledgement clears the count of segments that wait for one (`TcpSocketBase::SendEmptyPacket`). The pair then waits for a third segment, which a window of two cannot send. This is our reading of the two functions and of one trace, and ns-3's authors have not seen it. margay's receiver ACKs the segment it holds with that segment's own mark and holds the new one, so the ACK lets the next segment out.

On the machine of [performance.md](../../docs/performance.md), ns-3's example takes 177 s for the five simulated seconds and one run of margay's takes 2.0 s. The two are not the same model, as the table shows.

## Repeating a run

ns-3's manual says that with its fixed default seed "each run of the program will yield identical results", and that events scheduled for the same time run in the order they were scheduled. Two runs of the program printed the same link here. margay states more and tests it: a run gives the same checksum on the sequential executor and on the parallel one with any number of threads, on x86-64 and on ARM64. ns-3.49 has no executor on several threads in its tree. Its distributed executor runs over MPI, and we did not find in its documentation whether a distributed run gives the result of a sequential one.

## Differences

- The model acknowledges every packet unless `delayed_ack` is set. Then a receiver ACKs every second packet, and the one it holds when the mark of the next differs, as the paper's does. The analysis and the comparison with ns-3 on one link were run with every packet acknowledged in both simulators.
- The model has no handshake, no receive window and no selective acknowledgement.
- `linux-6.18` is written from Linux's `tcp_cwnd_reduction`, `tcp_cong_avoid_ai` and `dctcp_ssthresh`, in bytes where Linux counts packets. It was not compared with Linux. `ns-3.49` is written from ns-3's code and compared with ns-3 above.
- The share of marked packets is kept as an integer in parts of 2²⁰, so that a run gives the same checksum on every machine.
- The paper gives the fraction of bytes marked no first value. `dctcp-2010` starts from none, so its first cut changes nothing, and `linux-6.18` and ns-3 start from all (`dctcp_alpha_on_init`, `DctcpAlphaOnInit`). Every number here is taken long after the start, and the start still moves the period of `dctcp-2010`, by 0.4% with 2 flows and by 3% with 40. For short flows the start will matter more.
- A packet in ns-3 has 2 bytes of PPP header more. Its links are set 1502/1500 faster, so that a packet takes 1.2 µs in both.
- Section 4 of the paper is measured on a testbed of 45 servers with traffic from a production cluster. It is not reproduced: margay has no generator for that traffic yet.
- ns-2, which the paper used, was not built here. htsim has a DCTCP sender, but its queue marks a packet as it leaves, where the paper marks it as it arrives, and none of its built programs use it.

## To run it again

```console
$ cargo run --release --features mimalloc --example dctcp_2010
$ cargo run --release --features mimalloc --example dctcp_2010 -- 40 1
$ cargo run --release --features mimalloc --example dctcp_2010_bottlenecks
$ cargo run --release --features mimalloc --example dctcp_2010_bottlenecks -- 200 1000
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
