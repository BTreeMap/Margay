# Sizing router buffers

[Appenzeller, Keslassy and McKeown](https://doi.org/10.1145/1015467.1015499) (SIGCOMM 2004) show that a link shared by n long TCP flows needs a buffer of RTT × C/√n, not RTT × C. They check this in ns-2 and on a router. We run the 16 rows of the paper's table in margay and in ns-2.35. Link utilization differs by at most 0.7 points between the two. Both confirm the rule: utilization is at least 97.9% with a buffer of RTT × C/√n and at least 99.7% with twice that. With half of it both have 90% to 95%, below the 94.7% to 99.2% of the paper's ns-2 runs. The paper does not give the RTTs of its flows, and their spread alone changes this number by 10 points.

## Setup

As in Section 5.2 of the paper, the bottleneck is an OC3 link (155 Mb/s), packets are 1,500 bytes, the buffer is drop-tail, and RTT × C is 1,291 packets, which is an RTT of 100 ms. The paper gives nothing else about these runs. The rest is our choice, the same in both simulators: RTTs are uniform between 80 and 120 ms, flows start over the first 20 s, and we measure from 100 to 400 s. Senders are NewReno with no window limit and a minimum RTO of 1 s, the default of ns-2 in 2001. The paper used TCP Reno.

margay is `examples/appenzeller_2004.rs` with the preset [`appenzeller-2004`](../../src/model/presets/appenzeller-2004.md). ns-2 is [ns-2.tcl](ns-2.tcl) on ns-2.35 as packaged by Ubuntu 24.04, with `Agent/TCP/Newreno` and without limited transmit.

## Results

The table shows link utilization in percent. The first 3 columns of numbers are the paper's: its model, its ns-2 runs, and a Cisco GSR 12410.

| Flows | Buffer / (RTT × C/√n) | Packets | Model | ns-2 | Router | ns-2.35, our run | margay |
| --- | --- | --- | --- | --- | --- | --- | --- |
| 100 | 0.5 | 64 | 96.9 | 94.7 | 94.9 | 90.6 | 90.3 |
| | 1 | 129 | 99.9 | 99.3 | 98.1 | 98.1 | 97.9 |
| | 2 | 258 | 100 | 99.9 | 99.8 | 99.8 | 99.7 |
| | 3 | 387 | 100 | 99.8 | 99.7 | 100.0 | 100.0 |
| 200 | 0.5 | 46 | 98.8 | 97.0 | 98.6 | 93.2 | 93.0 |
| | 1 | 91 | 99.9 | 99.2 | 99.7 | 99.2 | 99.1 |
| | 2 | 182 | 100 | 99.8 | 99.8 | 99.9 | 99.9 |
| | 3 | 273 | 100 | 100 | 99.8 | 100.0 | 100.0 |
| 300 | 0.5 | 37 | 99.5 | 98.6 | 99.6 | 93.8 | 94.3 |
| | 1 | 74 | 100 | 99.3 | 99.8 | 99.5 | 99.4 |
| | 2 | 148 | 100 | 99.9 | 99.8 | 100.0 | 100.0 |
| | 3 | 222 | 100 | 100 | 100 | 100.0 | 100.0 |
| 400 | 0.5 | 32 | 99.7 | 99.2 | 99.5 | 94.2 | 94.9 |
| | 1 | 64 | 100 | 99.8 | 100 | 99.5 | 99.6 |
| | 2 | 128 | 100 | 100 | 100 | 100.0 | 100.0 |
| | 3 | 192 | 100 | 100 | 99.9 | 100.0 | 100.0 |

Both simulators ran with seed 1. In the first row, seeds 1 to 5 give 90.3 to 91.4 in margay and 90.5 to 91.3 in ns-2. For 400 flows with 32 packets they give 94.7 to 95.0 and 94.1 to 94.4.

margay drops 5% fewer packets than ns-2 in the first row, and 0.9% more with 400 flows and 32 packets. Part of the 5% comes from the sender. ns-2 halves the congestion window where RFC 5681 halves the data in flight, and it also grows the window on the ACK that ends a recovery. With these 2 rules margay drops 3% fewer. The rest is not traced.

## Spread of RTTs

The spread of RTTs decides how much the flows synchronize. The table shows utilization in margay / ns-2.35 for 4 rows of the table above.

| RTTs, ms | 100 flows, 64 packets | 100, 129 | 400, 32 | 400, 64 |
| --- | --- | --- | --- | --- |
| all 100 | 87.0 / 87.6 | 84.8 / 85.9 | 96.2 / 96.0 | 95.1 / 95.0 |
| 98 to 102 | 97.2 / 97.1 | 98.3 / 98.0 | 99.8 / 99.6 | 100.0 / 100.0 |
| 95 to 105 | 97.3 / 97.2 | 98.1 / 98.3 | 99.0 / 98.7 | 100.0 / 100.0 |
| 90 to 110 | 95.2 / 95.3 | 98.2 / 98.3 | 96.9 / 96.4 | 99.9 / 99.9 |
| 80 to 120 | 90.3 / 90.6 | 97.9 / 98.1 | 94.9 / 94.2 | 99.6 / 99.5 |
| 60 to 140 | 88.0 / 89.4 | 97.2 / 97.8 | 94.0 / 93.6 | 98.9 / 98.9 |
| 20 to 180 | 91.1 / 93.4 | 97.3 / 98.5 | 94.4 / 94.0 | 98.7 / 98.6 |

With equal RTTs all flows lose packets in the same RTT and the queue empties. A spread of 2% breaks the synchronization, and with half the buffer a wider one lowers the utilization again. The simulators agree within 0.7 points for spreads from 2% to 20%, within 1.4 with equal RTTs and at 40%, and within 2.3 at 80%.

## Sender

The sender matters as much. The table shows ns-2.35 with senders that the paper may have used, for the same 4 rows and RTTs of 80 to 120 ms.

| Sender in ns-2.35 | 100, 64 | 100, 129 | 400, 32 | 400, 64 |
| --- | --- | --- | --- | --- |
| NewReno, as above | 90.6 | 98.1 | 94.2 | 99.5 |
| NewReno, limited transmit | 90.4 | 98.2 | 95.7 | 99.7 |
| SACK, limited transmit | 91.1 | 98.3 | 95.4 | 99.6 |
| Reno | 81.1 | 94.5 | 89.5 | 98.3 |
| Reno, limited transmit | 80.8 | 94.0 | 90.2 | 98.2 |
| Reno, limited transmit, maximum window of 20 | 81.1 | 96.7 | 90.2 | 97.9 |
| the same, minimum RTO of 200 ms | 85.6 | 96.5 | 97.1 | 99.9 |
| The paper's ns-2 runs | 94.7 | 99.3 | 99.2 | 99.8 |

No sender matches the paper in all 4 rows, so we do not know what the paper ran. Its conclusion does not depend on it: with a buffer of RTT × C/√n every sender but Reno has a utilization of at least 98%.

## Differences

- ns-2's sender opens with a 40-byte packet instead of a handshake, has timers in ticks of 10 ms, and starts with an RTO of 3 s, where margay starts with 1 s.
- Not run: the paper's other figures, on short flows and mixes of flows.

## How to run

```console
$ cargo run --release --features mimalloc --example appenzeller_2004
$ cargo run --release --features mimalloc --example appenzeller_2004 -- 100 64 80 120 1
$ sudo apt install ns2
$ ns reproductions/appenzeller-2004/ns-2.tcl 100 64 80 120 1
$ ns reproductions/appenzeller-2004/ns-2.tcl 100 64 80 120 1 Reno 0.2 1 20
```

The arguments are the number of flows, the buffer in packets, the range of RTTs in ms and the seed. The last command also sets the sender, the minimum RTO in seconds, limited transmit and the maximum window.
