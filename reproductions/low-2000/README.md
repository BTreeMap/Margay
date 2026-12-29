# TCP Vegas

[Low, Peterson and Wang](https://www.cs.princeton.edu/techreports/2000/628.pdf) (2000, and Journal of the ACM 2002) derive the equilibrium of TCP Vegas. A flow keeps α packets in the queue, so N flows on a link have a queue of αN packets and equal rates, whatever their RTTs. The authors check this in ns-2. margay's Vegas reaches the same equilibrium: a queue of 9.9 packets, where the model has 10 and ns-2 has 9.8.

## Setup

As in Section 6.1.1, 5 Vegas flows with α = β = 2 packets share a 48 Mb/s link. Their round-trip propagation delays are 15, 15, 20, 30 and 40 ms, packets are 1,000 bytes, and the buffer never fills. Means are over 200 s, after 20 s of warm-up. margay is `examples/low_2000.rs` with the preset [`low-2000`](../../src/model/presets/low-2000.md).

## Results

| Propagation delay | RTT, model | margay | Rate, model | margay | Window, model | margay |
| --- | --- | --- | --- | --- | --- | --- |
| 15 ms | 17 ms | 17.2 ms | 1,200 KB/s | 1,180 KB/s | 20.4 packets | 20.3 |
| 15 ms | 17 ms | 17.2 ms | 1,200 KB/s | 1,182 KB/s | 20.4 | 20.4 |
| 20 ms | 22 ms | 22.5 ms | 1,200 KB/s | 1,179 KB/s | 26.4 | 26.6 |
| 30 ms | 32 ms | 32.8 ms | 1,200 KB/s | 1,202 KB/s | 38.4 | 39.4 |
| 40 ms | 42 ms | 42.0 ms | 1,200 KB/s | 1,256 KB/s | 50.4 | 52.8 |

The rates in the paper's ns-2 runs are 1,161 to 1,247 KB/s.

## Mean or minimum RTT

Vegas compares the RTT of the last window with the lowest RTT it has seen. ns-2 uses the mean RTT of the window. Linux and ns-3 use its minimum, which sees the queue at its shortest, so a flow keeps more than α packets queued. With the minimum the same 5 flows have a queue of 13.8 packets and unequal rates, 1,003 KB/s at 15 ms and 1,562 KB/s at 40 ms. A preset says which of the two it uses.

## Comparison with ns-3.49

The table shows the queue in packets for 1 to 8 flows of `TcpVegas` (α = 2, β = 4) on a 10 Mb/s link with an RTT of 40 ms. margay runs the same scenario with the preset `ns_3_49::VEGAS`.

| Flows | 1 | 2 | 4 | 8 |
| --- | --- | --- | --- | --- |
| ns-3.49 | 1.7 | 5.7 | 10.7 | 23.7 |
| margay | 3.3 | 7.7 | 12.7 | 28.7 |

ns-3 rounds the expected window down to whole segments and so counts up to 1 queued segment too many. Its flows stop growing sooner, which costs 0.5 to 0.6 packets per flow with 4 and 8 flows, 1.0 with 2 and 1.6 with 1.

## How to run

```console
$ cargo run --release --features mimalloc --example low_2000 -- 220
$ cargo run --release --features mimalloc --example bbr_2016 -- cc=vegas mbps=10 rtt=40 queue=1000 flows=4 seconds=120 from=40 every=200
$ reproductions/ns-3.sh reproductions/bbr-2016/ns-3.cc --cc=TcpVegas --mbps=10 --rtt=40 --queue=1000 --flows=4 --seconds=120 --from=40 --every=200
```
