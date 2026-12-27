# BBR version 3

BBR version 3 ([draft-ietf-ccwg-bbr-07](https://datatracker.ietf.org/doc/draft-ietf-ccwg-bbr/07/)) keeps the pace of [version 1](../bbr-2016/README.md) and adds what loss says of the path: a probe that loses more than 2% sets a bound on what is in flight. margay's version is written from the draft, and is compared here with two studies that measured the authors' Linux kernel on testbeds. Its queue agrees with one of them in every case the text gives, and its share beside CUBIC follows the other: Jain's index is within 0.08 of the measurement at six buffer sizes and within 0.12 at one.

## What was run

margay is `examples/bbr_2016.rs` with `cc=bbr3`. The algorithm is `src/model/tcp/bbr3.rs`, and its values are the preset `draft-ietf-ccwg-bbr-07`. As in both studies one link of 100 Mb/s with a drop-tail queue is the bottleneck, and buffers are given in BDPs. Packets have 1,500 bytes. The ranges are over three seeds, from which each flow draws the times between its probes.

## The queue

[Bless et al.](https://dl.ifip.org/db/conf/networking/networking2025/1571125683.pdf) (IFIP Networking 2025) run flows for 60 s, 30 times each, and report the queueing delay in multiples of the lowest RTT. margay samples it every millisecond after the first 10 s.

| Flows, lowest RTT, buffer | The paper | margay |
| --- | --- | --- |
| 1 of version 1, 50 ms, 8 BDPs | peaks of 0.25 to 0.3 | peaks of 0.26 |
| 1 of version 3, 50 ms, 8 BDPs | peaks near 1.25³ − 1 = 0.95 | peaks of 0.90 |
| 2, 50 ms, 0.8 BDP | median above 0.4, up to 0.6% lost | median 0.40 to 0.52, 0.26% to 0.30% lost |
| 2, 50 ms, 1 BDP | median above 0.5, up to 0.6% lost | median 0.47 to 0.57, 0.27% to 0.35% lost |
| 2, 50 ms, 2 and 8 BDPs | median above 1.0, at times above 1.5 | median 1.13 to 1.18, 99th percentile 1.50 to 1.54 |
| 32, 10 ms, 8 BDPs, no allowance for offloads | median 3.67 | median 3.26 to 3.42 |

A probe lasts until three round trips have shown no more bandwidth, and each of them multiplies what is in flight by the gain of 1.25. With the pace 1% below the estimate, as the draft has it, that is (1.25 · 0.99)³ − 1 = 0.90.

## Beside CUBIC and beside itself

[Zeynali et al.](https://balakrishnanc.github.io/papers/zeynali-pam2024.pdf) (PAM 2024) run two flows with an RTT of 100 ms for 300 s, and give Jain's index of their throughputs, 1 for equal shares and 0.5 for one flow with everything.

| Buffer, BDPs | With CUBIC, the paper | margay | A second flow after 15 s, the paper | margay |
| --- | --- | --- | --- | --- |
| 0.25 | 0.620 | 0.592 to 0.597 | 0.978 | 0.995 to 1.000 |
| 0.5 | 0.625 | 0.573 to 0.578 | 0.971 | 0.994 to 1.000 |
| 1 | 0.618 | 0.594 to 0.604 | 0.974 | 0.914 to 0.988 |
| 2 | 0.945 | 0.867 to 0.940 | 0.975 | 0.993 to 0.999 |
| 4 | 0.923 | 0.951 to 0.965 | 0.963 | 0.993 to 0.999 |
| 8 | 0.882 | 0.971 to 0.998 | 0.981 | 0.993 to 0.999 |
| 16 | 0.829 | 0.809 to 0.834 | 0.922 | 0.993 to 0.999 |

Up to 1 BDP version 3 takes 86 to 89 Mb/s of the link and CUBIC 6 to 9. At 2 BDPs it gets 1.7 to 2.3 times as much as CUBIC, at 8 BDPs 1.1 to 1.4 times, and at 16 BDPs CUBIC gets 2.6 to 2.9 times as much. Two flows of version 3 that start together have an index of 0.986 to 1.000, where the paper has 0.984 to 0.999.

A late flow catches up sooner in margay. The paper reports more than four minutes with 16 BDPs. In margay the second flow has four fifths of the first one's goodput after 40 to 55 s. The queue of the two is never longer than 1.9 BDPs, so every buffer from 2 BDPs on gives the same run. The paper measured a kernel of 2023, and the draft has changed since.

## Random loss

Goodput in Mb/s of one flow for 60 s at 100 Mb/s and 100 ms, with packets lost on the link at random.

| Loss rate | Version 1 | Version 3 | CUBIC |
| --- | --- | --- | --- |
| 0.01% | 94.8 | 91.3 to 92.1 | 22.5 to 46.8 |
| 0.1% | 94.4 to 94.6 | 88.2 to 88.3 | 5.6 to 7.3 |
| 1% | 92.0 to 92.5 | 83.4 to 85.1 | 1.5 to 1.8 |
| 2% | 89.9 to 90.1 | 7.3 to 42.1 | 1.1 to 1.2 |
| 5% | 83.9 to 84.3 | 1.9 to 3.4 | 0.6 to 0.7 |

The draft sets 1% as the loss that version 3 is to bear and 2% as the loss at which a probe went too high, and that is where its goodput falls.

## Left out

- The allowance for offloads: segments leave one by one.
- Undoing the reaction to a loss that was none, and a flow that idles.
- ECN, which the draft leaves for later.

## To run it again

```console
$ cargo run --release --features mimalloc --example bbr_2016 -- cc=bbr3 rtt=50 queue=333 flows=2 from=10 every=1
$ cargo run --release --features mimalloc --example bbr_2016 -- cc=bbr3 queue=833 others=1 seconds=300
$ cargo run --release --features mimalloc --example bbr_2016 -- cc=bbr3 queue=833 flows=2 apart=15000 seconds=300 from=15
$ cargo run --release --features mimalloc --example bbr_2016 -- cc=bbr3 loss=10000 queue=5000
```
