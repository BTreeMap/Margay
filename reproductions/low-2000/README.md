# Vegas keeps two packets queued for each flow

[Low, Peterson and Wang](https://www.cs.princeton.edu/techreports/2000/628.pdf) (2000, and Journal of the ACM 2002) work out where TCP Vegas settles. A flow that wants α packets queued gets them, so N flows on a link have αN packets in its queue and equal rates, whatever their RTTs. The authors check that with ns-2. margay's Vegas settles at the same point: 9.8 packets queued where the model has 10 and ns-2 had 9.8.

## What was run

margay is `examples/low_2000.rs` with the preset [`low-2000`](../../src/model/presets/low-2000.md), the paper's Section 6.1.1. Five flows of Vegas with α and β of 2 packets share 48 Mb/s. Their propagation delays both ways are 15, 15, 20, 30 and 40 ms, the packets have 1,000 bytes, and no buffer is ever full. The means are over 200 s, after 20 s.

## Results

The table shows each flow as the model has it and as margay runs it. The rates of the paper's own runs of ns-2 are between 1,161 and 1,247 KB/s.

| Propagation | RTT: model | margay | Rate: model | margay | Window: model | margay |
| --- | --- | --- | --- | --- | --- | --- |
| 15 ms | 17 ms | 17.2 ms | 1,200 KB/s | 1,184 KB/s | 20.4 packets | 20.4 |
| 15 ms | 17 ms | 17.2 ms | 1,200 KB/s | 1,184 KB/s | 20.4 | 20.4 |
| 20 ms | 22 ms | 22.5 ms | 1,200 KB/s | 1,180 KB/s | 26.4 | 26.6 |
| 30 ms | 32 ms | 32.8 ms | 1,200 KB/s | 1,185 KB/s | 38.4 | 38.8 |
| 40 ms | 42 ms | 42.0 ms | 1,200 KB/s | 1,266 KB/s | 50.4 | 53.2 |

## Which RTT counts

Vegas compares the RTT of a window of data with the lowest RTT it has seen. ns-2 takes the mean RTT of the window. Linux and ns-3 take the lowest, which sees the queue at its shortest, so that a flow keeps more packets queued than it asks for. With the lowest RTT the same five flows have 13.8 packets in the queue, and their rates are no longer equal: 1,003 KB/s at 15 ms and 1,562 KB/s at 40 ms. A preset therefore says which of the two it takes.

## Beside ns-3

The table shows the packets in the queue of a link of 10 Mb/s with an RTT of 40 ms, for 1 to 8 flows of ns-3's `TcpVegas`, with α of 2 and β of 4. margay is `examples/bbr_2016.rs` with the preset `ns_3_49::VEGAS`, and ns-3 runs the same scenario.

| Flows | 1 | 2 | 4 | 8 |
| --- | --- | --- | --- | --- |
| ns-3.49 | 1.7 | 5.7 | 10.7 | 23.7 |
| margay | 3.3 | 7.7 | 13.7 | 29.7 |

The packet on the wire is not counted in either. ns-3 rounds the window that a flow would have without a queue down to whole segments, and so counts up to one segment more as queued. Its flows stop growing sooner, which makes 0.75 packets per flow with four and eight flows, 1.0 with two and 1.7 with one.

## To run it again

```console
$ cargo run --release --features mimalloc --example low_2000 -- 220
$ cargo run --release --features mimalloc --example bbr_2016 -- cc=vegas mbps=10 rtt=40 queue=1000 flows=4 seconds=120 from=40 every=200
$ reproductions/ns-3.sh reproductions/bbr-2016/ns-3.cc --cc=TcpVegas --mbps=10 --rtt=40 --queue=1000 --flows=4 --seconds=120 --from=40 --every=200
```
