# BBR

[BBR](https://doi.org/10.1145/3012426.3022184) (Cardwell et al., ACM Queue 2016) paces at the highest rate at which the path has delivered of late, and keeps about two BDPs in flight. It reads two signals that Reno and CUBIC do not, the rate of delivery and the lowest RTT. margay's version 1 fills a link of 10 Mb/s with a queue of 4 packets on average, where the paper reports essentially none, and its goodput under random loss is what its gains say within 2%. ns-3.49 keeps 27 packets in the same queue. That comes from one comparison in its rate samples, and with it corrected ns-3 keeps 3.

## What was run

margay is `examples/bbr_2016.rs`. The algorithm, `src/model/tcp/bbr.rs`, is written from the paper and the authors' Linux code, and its values are the preset `bbr-2016`. It runs over the sender with SACK, `Recovery::Rack`: losses are found by time (RFC 8985), and each ACK gives a sample of the delivery rate. ns-3 is [ns-3.cc](ns-3.cc), the same path with `TcpBbr` of ns-3.49.

Every flow has a host of its own at each end, at 1 Gb/s. Between them is one link with a drop-tail queue. Segments carry 1,448 bytes, and every segment is acknowledged.

## One flow

The link has 10 Mb/s, the RTT is 40 ms, and the queue holds 100 packets, as in the paper's Figure 5 and the example of ns-3. The BDP is 34.5 segments. The run lasts 60 s, and the queue is sampled every 10 ms.

| | margay | ns-3.49 | ns-3.49, corrected |
| --- | --- | --- | --- |
| Goodput, Mb/s | 9.460 | 9.447 | 9.446 |
| Highest queue in Startup, packets | 69 | 68 | 65 |
| Mean queue after the first second | 4.0 | 27.3 | 3.1 |
| Highest queue after the first second | 13 | 41 | 12 |
| First ProbeRTT, and how long it lasts | 10.16 s, 0.25 s | 10.05 s, 0.28 s | 10.05 s, 0.24 s |

Startup leaves a queue of two BDPs, which the paper gives as its limit. Drain empties it, and from then on each cycle of eight phases fills it by a quarter of a BDP and empties it again.

## The rate sample of ns-3.49

The estimate of the bandwidth in ns-3 is 9.95 Mb/s, 3% above the 9.64 at which segments get through, one segment in a window of 33. BBR paces 1% below its estimate, so ns-3 sends faster than the link carries, and the queue grows until cwnd stops it.

A sample is the bytes delivered while a segment was on its way over the time they took. When two segments leave between two ACKs, they saw the same count of bytes delivered. For the second of them `TcpRateLinux::SkbDelivered` keeps the time of the first, because it compares the counts with `>`, while the bytes include the second. [rate-sample.patch](rate-sample.patch) makes it `>=`. The pace is then 9.544 Mb/s, 99% of the link to four digits, and the queue is margay's.

## Goodput against random loss

The link has 100 Mb/s, the RTT is 100 ms, packets are lost on the link at random, and a flow lasts 60 s, as in the paper's Figure 8. Goodput is in Mb/s, over three seeds.

| Loss rate | Most that can arrive | BBR | CUBIC |
| --- | --- | --- | --- |
| 0.001% | 96.5 | 94.8 | 95.5 |
| 0.01% | 96.5 | 94.8 | 22.5 to 46.8 |
| 0.1% | 96.4 | 94.4 to 94.6 | 5.6 to 7.3 |
| 1% | 95.6 | 92.0 to 92.5 | 1.5 to 1.8 |
| 2% | 94.6 | 89.9 to 90.1 | 1.1 to 1.2 |
| 5% | 91.7 | 83.9 to 84.3 | 0.6 to 0.7 |
| 10% | 86.9 | 74.1 to 74.3 | 0.4 |
| 15% | 82.1 | 4.3 to 61.3 | 0.3 |
| 20% | 77.2 | 21.7 to 28.6 | 0.2 to 0.3 |
| 30% | 67.6 | 0.9 to 9.6 | 0.1 to 0.2 |

In the paper CUBIC loses nine tenths of its goodput at 0.1% loss and stalls above 1%, and BBR is at the most that can arrive up to 5% and close to it up to 15%. margay agrees on CUBIC. Its BBR is below that limit by 8% at 5% loss and by 14% at 10%, and that follows from the gains. The phase that probes at 1.25 fills the link, so the estimate is the link rate times 1 − p. The six phases at a gain of 1 pace at 99% of that and lose p again. With the time spent in ProbeRTT this gives 90.9, 83.7 and 75.2 Mb/s at 1%, 5% and 10%, within 2% of what margay measures. Above p = 1 − 1/(1.25 × 0.99), which is 19%, even that phase delivers less than the estimate it began with, and the estimate falls from round to round. Close below it, at 15%, a flow whose Startup ended early may not recover in 60 s, which is the 4.3.

At 1% loss ns-3 reaches 87.5 Mb/s. It has no RACK, so a segment lost twice waits for the RTO.

## Several flows

| BBR flows, 100 Mb/s and 10 ms | Median queue, BDPs | Jain's index |
| --- | --- | --- |
| 1 | 0.02 | 1 |
| 2 | 1.06 | 1.000 |
| 5 | 1.19 | 0.999 |
| 10 | 1.44 | 0.999 |

The table shows the last 20 of 60 s. Flows that start apart enter ProbeRTT together after the first and have equal shares a few cycles later, as in the paper's Figure 6. The queue of a BDP and more comes from the estimates: each is the best of ten rounds, together they are more than the link has, and cwnd, at two BDPs, is what holds the flows back.

## Beside CUBIC

The table shows the share of a link of 10 Mb/s and 40 ms that one BBR flow takes from one CUBIC flow, between 60 and 260 s. The model is equations 9 to 11 of [Ware et al.](https://par.nsf.gov/servlets/purl/10121285), IMC 2019, who report a median error of 5% against measurements with Linux.

| Buffer, BDPs | margay | ns-3.49 | ns-3.49, corrected | Model |
| --- | --- | --- | --- | --- |
| 2 | 0.41 to 0.44 | 0.62 | 0.51 | 0.78 |
| 8 | 0.45 | 0.26 | 0.39 | 0.55 |
| 64 | 0.04 to 0.06 | 0.08 | 0.15 | 0.37 |

margay and the corrected ns-3 are nearer to each other than to the model. The model takes the lowest RTT to be that of the queue CUBIC keeps while BBR is in ProbeRTT. In both simulators CUBIC backs off within the ten seconds that BBR remembers, the lowest RTT is that of a shorter queue, and BBR's window is smaller. We did not reproduce the testbed.

## Not here

- The paper's Figure 3, a link whose rate changes under a flow: the rate of a link is fixed in margay.
- Left out of version 1: the estimate for policers, and the allowance for ACKs that come in bunches, which Linux and ns-3 have.

## Time taken

One flow for 60 s on one core of the machine of [performance.md](../../docs/performance.md). At 100 Mb/s with loss, ns-3 spends its time on the scoreboard.

| Path | Loss rate | ns-3.49 | margay |
| --- | --- | --- | --- |
| 10 Mb/s, 40 ms | 0 | 2.0 s | 0.03 s |
| 100 Mb/s, 100 ms | 0.01% | 21.9 s | 0.15 s |
| | 1% | 503 s | 0.15 s |

## To run it again

```console
$ cargo run --release --features mimalloc --example bbr_2016 -- mbps=10 rtt=40 queue=100 every=10
$ cargo run --release --features mimalloc --example bbr_2016 -- loss=1000 queue=5000
$ cargo run --release --features mimalloc --example bbr_2016 -- rtt=10 queue=1000 flows=5 apart=1000 from=40 every=10
$ cargo run --release --features mimalloc --example bbr_2016 -- mbps=10 rtt=40 queue=267 others=1 seconds=260 from=60
$ reproductions/ns-3.sh reproductions/bbr-2016/ns-3.cc --mbps=10 --rtt=40 --queue=100 --every=10
$ export NS3_PATCH=reproductions/bbr-2016/rate-sample.patch
```

After the last line the script runs a second ns-3, with the sample corrected, which it builds first.
