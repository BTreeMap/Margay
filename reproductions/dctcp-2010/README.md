# DCTCP

In [DCTCP](https://doi.org/10.1145/1851275.1851192) (Alizadeh et al., SIGCOMM 2010) switches mark packets above a queue threshold K, and senders reduce their window by the fraction of marked packets. This page has 5 comparisons.

- With the analysis in Section 3.3 of the paper: for 2, 10 and 40 long flows the maximum queue is within 1 packet.
- With ns-2 and the code of the authors: for the same flows the maximum queue is within 2 packets, and the period of its oscillations within 2.5%.
- With ns-3.49 under the same rules: the maximum queue is within 1 packet, and the period within 1.2%.
- With ns-3.49 for Reno and CUBIC, which react to a mark as to a loss (RFC 3168): the maximum queue is within 1 packet, and the period within 1.5% except for 2 Reno flows and 40 CUBIC flows.
- With the paper's testbed with 2 bottlenecks: the throughput of each group of senders is within 2.4%, except with delayed ACKs and a minimum window of 1 segment.

margay is `examples/dctcp_2010.rs` and `examples/dctcp_2010_bottlenecks.rs`. Every sender below is a preset: [`dctcp-2010`](../../src/model/presets/dctcp-2010.md), [`ns-3.49`](../../src/model/presets/ns-3.49.md) or [`linux-6.18`](../../src/model/presets/linux-6.18.md).

## Queue length and the analysis

N senders share a 10 Gb/s link to one receiver. The RTT is 100 µs, packets are 1,500 bytes, K is 40 packets, and g is 1/16. Flows start 7 µs apart and never end. We sample the queue once per packet time from 50 to 150 ms.

The analysis predicts a maximum queue of K + N, an amplitude of the queue oscillations of ½√(2N(C × RTT + K)), and a period of ½√(2(C × RTT + K)/N) RTTs, where C × RTT is 83.3 packets. In margay the amplitude is the range from the 1st to the 99th percentile of the queue, and the period is the time between 2 window reductions of a flow, over an RTT that includes the mean queueing delay.

| Flows | Max queue, analysis | margay | Amplitude, analysis | margay | Period, analysis | margay |
| --- | --- | --- | --- | --- | --- | --- |
| 2 | 42 | 43 | 11.1 | 9 | 5.55 | 5.39 |
| 10 | 50 | 51 | 24.8 | 23 | 2.48 | 2.54 |
| 40 | 80 | 81 | 49.7 | 47 | 1.24 | 1.46 |

No packet is dropped and the queue never empties, so the link is fully utilized. With 40 flows a window is 3 packets. The amplitude is then 5% below the analysis and the period 18% above. The paper says the same of its ns-2 runs: the analysis is best below 10 flows, and at 40 flows the queue varies less because the flows desynchronize.

## The authors' ns-2

[ns-2.tcl](ns-2.tcl) has the same flows on ns-2.35 with the DCTCP that the first author of the paper wrote. The authors of [pFabric](../pfabric-2013/README.md) and [PIAS](../pias-2015/README.md) have published it, and `ns-2.sh` there builds it. The scripts that come with it let a window grow by a whole packet once as many ACKs have come as it has packets, with a part of a packet counted as one. The analysis has a window grow evenly. margay runs with the preset `dctcp-2010`, and grows its windows as these scripts do.

| Flows | Max queue, ns-2 | margay | Amplitude, ns-2 | margay | Period, ns-2 | margay |
| --- | --- | --- | --- | --- | --- | --- |
| 2 | 42 | 43 | 11 | 11 | 5.72 | 5.80 |
| 10 | 51 | 51 | 20 | 22 | 2.77 | 2.84 |
| 40 | 78 | 80 | 48 | 57 | 1.80 | 1.78 |

In ns-2 the sender reduces its window at the first ACK with an echo, and does not grow it with that ACK. All others grow it, those with an echo too. margay's `Reduction::Immediate` does the same.

## ns-3.49

[ns-3.cc](ns-3.cc) builds the scenario from ns-3's parts: a RED queue with a single threshold and no averaging, `TcpDctcp`, and a `BulkSendApplication` per flow. ns-3 as shipped spreads a window reduction over an RTT (PRR, RFC 6937) and does not grow the window meanwhile, as [Linux](https://github.com/torvalds/linux/blob/v6.18/net/ipv4/tcp_input.c) does. With `--prr=0` it reduces the window immediately, and still does not grow it for an RTT. The preset `ns-3.49` has ns-3's rules, 5 of which differ from the paper's.

| Flows | Reduction | Max queue, ns-3 | margay | Amplitude, ns-3 | margay | Period, ns-3 | margay |
| --- | --- | --- | --- | --- | --- | --- | --- |
| 2 | immediate | 42 | 43 | 10 | 9 | 5.92 | 5.86 |
| | PRR, as shipped | 43 | 43 | 17 | 16 | 4.98 | 4.92 |
| 10 | immediate | 51 | 51 | 28 | 29 | 3.04 | 3.05 |
| | PRR, as shipped | 50 | 51 | 34 | 34 | 2.86 | 2.84 |
| 40 | immediate | 82 | 81 | 74 | 75 | 1.96 | 1.97 |
| | PRR, as shipped | 82 | 82 | 76 | 79 | 1.92 | 1.93 |

With 40 flows a window is 3 packets, so rounding matters. Linux and ns-3 add a segment to a window once as many are acknowledged as it has whole segments, and PRR rounds up what may leave. margay does the same. In Linux a window is always a whole number of segments, and what a reduction takes off is rounded down. With 40 flows and the preset `linux-6.18` this shortens the period from 1.97 to 1.54 RTTs.

PRR makes the queue oscillate more than the analysis predicts. The queue stays above K for longer, and the marks that keep arriving start a second reduction as soon as the first ends. In a trace of ns-3 with 2 flows a window went from 65.8 to 58.8 packets in 2 reductions, where a single one would have left 62.4.

## Reno and CUBIC with classic ECN

With the ECN of RFC 3168 the receiver sets ECE on every ACK from a mark on until the sender confirms it with CWR, and the sender reduces its window as for a loss, once per window. The scenario is that of the table above, with `TcpLinuxReno` and `TcpCubic` in place of `TcpDctcp`, and PRR as shipped.

| Sender | Flows | Max queue, ns-3 | margay | Amplitude, ns-3 | margay | Period, ns-3 | margay |
| --- | --- | --- | --- | --- | --- | --- | --- |
| Reno | 2 | 43 | 43 | 41 | 41 | 25.8 | 24.7 |
| | 10 | 51 | 51 | 50 | 50 | 6.72 | 6.82 |
| | 40 | 80 | 81 | 79 | 80 | 2.29 | 2.27 |
| CUBIC | 2 | 42 | 42 | 41 | 41 | 31.4 | 31.4 |
| | 10 | 50 | 49 | 47 | 47 | 9.11 | 9.13 |
| | 40 | 77 | 77 | 76 | 76 | 3.07 | 3.26 |

With an immediate reduction all 6 periods are within 2.6%. For 40 CUBIC flows with PRR the queue settles into one of several patterns, by when the flows start. With 60 values from 0.2 to 12 µs between 2 starts, margay's period is 3.09 to 3.64 RTTs. With 8 values from 1 to 8 µs, that of ns-3 is 3.07 to 3.10.

ns-3 has its CUBIC from Linux, and margay's here is the preset `linux-6.18`. It differs from RFC 9438 once a window is as large again as before its reduction. From then on the RFC adds 1 segment per RTT, and Linux 0.53 as before. With 2 flows the RFC's rule has a period of 24 RTTs.

## Two bottlenecks on the testbed

In Figure 17 of the paper, 2 switches are connected at 10 Gb/s and hosts have 1 Gb/s. Of the senders, 10 at the first switch (S1) and 10 at the second (S3) send to one receiver at the second switch, and 20 more at the first switch (S2) send to a receiver of their own at the second. S1 crosses both bottlenecks. K is 20 packets at 1 Gb/s and 65 at 10 Gb/s. We take 10 µs per link from ns-3's example, since the paper does not give the delay.

The table shows the mean throughput per sender in Mb/s. The receivers of the testbed ACK every second packet. In the rows with delayed ACKs, a single packet is acknowledged after 200 ms and the minimum RTO is 1 s, which are ns-3's timers.

| Run | S1 | S3 | S2 |
| --- | --- | --- | --- |
| Testbed in the paper | 46 | 54 | about 475 |
| margay, `dctcp-2010`, every packet acknowledged | 44.9 | 55.1 | 477.6 |
| margay, `linux-6.18`, delayed ACKs | 45.1 | 54.9 | 477.5 |
| margay, `dctcp-2010`, delayed ACKs | 0.1 | 99.9 | 499.9 |
| margay, `dctcp-2010` with a minimum window of 2, delayed ACKs | 44.9 | 55.1 | 477.5 |
| ns-3.49, its example for this figure | 21.7 | 78.3 | 489.0 |
| ns-3.49 with the paper's thresholds | 0.5 | 99.5 | 499.6 |
| the same, every packet acknowledged | 37.8 | 62.2 | 480.9 |
| the same with a minimum window of 2, delayed ACKs | 1.3 | 98.7 | 499.2 |

Windows are 1 or 2 packets here, because 20 flows share a BDP of 5.4 packets plus a threshold of 20. A sender with 1 packet in flight waits for the receiver's delayed ACK timer. So the minimum window decides the result. The paper does not give one, and `dctcp-2010` has 1 segment. Linux has 2, and with 2 margay matches the testbed for all 3 settings of the timers that we tried.

In ns-3 a minimum window of 2 is not enough. When the ECN state changes between the 2 segments of a pair, its receiver sends an ACK for the data before them, and sending any ACK resets the count of unacknowledged segments. The pair then waits for the 200 ms timer. This is our reading of `TcpDctcp::CeState0to1`, `TcpSocketBase::SendEmptyPacket` and one trace. margay's receiver acknowledges the segment it holds before it takes the new one.

ns-3's example (`dctcp-example.cc`) also marks at random between 2 thresholds, and its device queue of 100 packets sits below the RED queue, which does not count it. The rows after it use a device queue of 1 packet.

## Differences

- The paper gives no initial value for α. `dctcp-2010` starts at 0, Linux and ns-3 at 1. The numbers above are taken long after the start, and the periods with either value are within 0.4%.
- `linux-6.18` is written from the source of Linux and has not been compared with a running kernel.
- Not run: the paper's benchmark with production traffic on 45 servers.

## How to run

```console
$ cargo run --release --features mimalloc --example dctcp_2010
$ cargo run --release --features mimalloc --example dctcp_2010 -- classic
$ cargo run --release --features mimalloc --example dctcp_2010_bottlenecks
$ cargo run --release --features mimalloc --example dctcp_2010_bottlenecks -- 200 1000
$ target/ns2-pias/ns reproductions/dctcp-2010/ns-2.tcl 10
$ reproductions/ns-3.sh reproductions/dctcp-2010/ns-3.cc --flows=2
$ reproductions/ns-3.sh reproductions/dctcp-2010/ns-3.cc --flows=2 --prr=0
$ reproductions/ns-3.sh reproductions/dctcp-2010/ns-3.cc --flows=2 --tcp=cubic
$ reproductions/ns-3.sh reproductions/dctcp-2010/ns-3-example.patch
$ reproductions/ns-3.sh reproductions/dctcp-2010/ns-3-example.patch --deviceQueue=1p \
    --minTh1=19 --maxTh1=19 --minTh10=64 --maxTh10=64 --delAckCount=1
```

The fourth command has delayed ACKs: the timer of the receiver and the minimum RTO, in ms. The first run of [pias-2015/ns-2.sh](../pias-2015/ns-2.sh) builds `target/ns2-pias/ns`. [ns-3-example.patch](ns-3-example.patch) adds the options of the last command to ns-3's example, and `--leastWindow` for the minimum window. Its thresholds are 1 below the paper's because the device queue holds a packet that RED does not count. Averages are written to `target/reproductions/dctcp-2010-ns-3-example/dctcp-example-fairness.dat`.
