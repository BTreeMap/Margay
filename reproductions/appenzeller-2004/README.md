# Buffer sizing

[Appenzeller, Keslassy and McKeown](https://doi.org/10.1145/1015467.1015499) (SIGCOMM 2004) say that n long TCP flows keep a link busy behind a buffer of RTT × C/√n packets, where the rule of the time asked for RTT × C. They check it in ns-2 and on a router. margay and ns-2.35 run the same scenario here, and agree on the share of the link used to 0.8 points in all 16 rows of the paper's table. Both confirm the rule: 97.9% or more of the link is used with the rule's buffer and 99.7% or more with twice it. With half of it both give 90% to 95%, where the paper's ns-2 column has 94.7% to 99.2%. The paper does not give the round trips of its flows, and their spread alone moves that number by ten points in both simulators.

## What was run

margay is `examples/appenzeller_2004.rs`, and ns-2 is `reproductions/appenzeller-2004/ns-2.tcl`, on ns-2.35 as Ubuntu 24.04 packages it. Senders at one switch send to a receiver at another over a link of 155 Mb/s with packets of 1,500 bytes, as in the paper's Section 5.2. The buffer is the paper's, in packets, and drops an arrival when it is full. The paper's RTT × C of 1,291 packets is a round trip of 100 ms at that speed.

The paper gives nothing else about the runs behind its table, so the rest is our choice, the same in both simulators. Round trips are uniform from 80 to 120 ms. Flows start over the first 20 s, and the link is watched from 100 s to 400 s. The sender is NewReno with no limit on its window and a minimum RTO of 1 s, which ns-2 took as its default in 2001. ns-2.35 has 200 ms. ns-2's sender is `Agent/TCP/Newreno` without limited transmit, which margay does not have. The paper used TCP Reno.

## Results

The table gives the percent of the link used. The first three columns of numbers are the paper's: the least its model allows, its ns-2 runs, and its router, a Cisco GSR 12410.

| Flows | Buffer, times the rule | Packets | Model | ns-2 | Router | ns-2.35 here | margay |
| --- | --- | --- | --- | --- | --- | --- | --- |
| 100 | 0.5 | 64 | 96.9 | 94.7 | 94.9 | 90.6 | 89.8 |
| | 1 | 129 | 99.9 | 99.3 | 98.1 | 98.1 | 97.9 |
| | 2 | 258 | 100 | 99.9 | 99.8 | 99.8 | 99.7 |
| | 3 | 387 | 100 | 99.8 | 99.7 | 100.0 | 100.0 |
| 200 | 0.5 | 46 | 98.8 | 97.0 | 98.6 | 93.2 | 93.0 |
| | 1 | 91 | 99.9 | 99.2 | 99.7 | 99.2 | 99.2 |
| | 2 | 182 | 100 | 99.8 | 99.8 | 99.9 | 99.9 |
| | 3 | 273 | 100 | 100 | 99.8 | 100.0 | 100.0 |
| 300 | 0.5 | 37 | 99.5 | 98.6 | 99.6 | 93.8 | 94.4 |
| | 1 | 74 | 100 | 99.3 | 99.8 | 99.5 | 99.5 |
| | 2 | 148 | 100 | 99.9 | 99.8 | 100.0 | 100.0 |
| | 3 | 222 | 100 | 100 | 100 | 100.0 | 100.0 |
| 400 | 0.5 | 32 | 99.7 | 99.2 | 99.5 | 94.2 | 94.9 |
| | 1 | 64 | 100 | 99.8 | 100 | 99.5 | 99.6 |
| | 2 | 128 | 100 | 100 | 100 | 100.0 | 100.0 |
| | 3 | 192 | 100 | 100 | 100 | 100.0 | 100.0 |

Both simulators ran with seed 1. With seeds 1 to 5 margay gives 89.8 to 90.8 in the first row and 94.8 to 95.0 for 400 flows behind 32 packets. The buffers of the two simulators drop the same number of packets within 0.4%: 65,796 in ns-2 and 65,572 in margay in the first row, and 278,808 and 279,777 for 400 flows behind 32 packets.

## What the paper does not give

The spread of round trips decides how far the flows fall into step. The table gives the percent used in margay and, after the stroke, in ns-2.35, for four rows of the table above.

| Round trips, ms | 100 flows, 64 packets | 100, 129 | 400, 32 | 400, 64 |
| --- | --- | --- | --- | --- |
| all 100 | 86.6 / 87.6 | 84.8 / 85.9 | 94.0 / 96.0 | 94.0 / 95.0 |
| 98 to 102 | 97.2 / 97.1 | 98.3 / 98.0 | 99.8 / 99.6 | 100.0 / 100.0 |
| 95 to 105 | 97.2 / 97.2 | 98.2 / 98.3 | 98.9 / 98.7 | 100.0 / 100.0 |
| 90 to 110 | 94.8 / 95.3 | 98.1 / 98.3 | 96.8 / 96.4 | 99.9 / 99.9 |
| 80 to 120 | 89.8 / 90.6 | 97.9 / 98.1 | 94.9 / 94.2 | 99.6 / 99.5 |
| 60 to 140 | 87.9 / 89.4 | 97.2 / 97.8 | 94.1 / 93.6 | 99.0 / 98.9 |
| 20 to 180 | 91.0 / 93.4 | 97.3 / 98.5 | 94.3 / 94.0 | 98.7 / 98.6 |

With round trips all alike, every flow loses a packet in the same round trip and the link empties. A spread of a few percent is enough to end that, and a wider one lowers the share used again when the buffer is half the rule's. The two simulators follow each other through all of it: within 0.8 points from the second row to the fifth, within 1.5 in the sixth and within 2.4 in the last. With the rule's buffer or more, the spread matters little once it is not zero.

The sender matters as much. ns-2.35 was also run with the senders the paper may have had, with round trips from 80 to 120 ms. The columns are the same four rows.

| Sender in ns-2.35 | 100, 64 | 100, 129 | 400, 32 | 400, 64 |
| --- | --- | --- | --- | --- |
| NewReno, as above | 90.6 | 98.1 | 94.2 | 99.5 |
| NewReno with limited transmit | 90.4 | 98.2 | 95.7 | 99.7 |
| SACK with limited transmit | 91.1 | 98.3 | 95.4 | 99.6 |
| Reno | 81.1 | 94.5 | 89.5 | 98.3 |
| Reno with limited transmit | 80.8 | 94.0 | 90.2 | 98.2 |
| Reno, limited transmit, a window of 20 packets at most | 81.1 | 96.7 | 90.2 | 97.9 |
| Reno, all of that, and a minimum RTO of 200 ms | 85.6 | 96.5 | 97.1 | 99.9 |
| The paper's ns-2 column | 94.7 | 99.3 | 99.2 | 99.8 |

Reno, which the paper names, uses 5 to 10 points less of the link than NewReno behind half the rule's buffer. No row reaches the paper's column in all four places. With round trips from 90 to 110 ms NewReno gives 95.3, 98.3, 96.4 and 99.9. We cannot say what the paper ran, and its conclusion does not depend on it: with the rule's buffer every sender but Reno uses 98% or more.

## Time taken

On the machine of [performance.md](../../docs/performance.md), start to exit, the best of three runs taken in turn: 100 flows behind 64 packets take ns-2.35 7.72 s and margay 2.27 s, and 400 flows behind 64 packets take 11.80 s and 2.88 s. That is 3.4 and 4.1 times, for 400 simulated seconds.

## Differences

- margay's window has no limit from the receiver. ns-2's has one, set to 100,000 packets here.
- ns-2's sender opens with a packet of 40 bytes in place of a handshake, counts its timers in ticks of 10 ms, and waits 3 s at first where margay waits 1 s.
- The two draw round trips and start times from different random numbers, so only the shares are compared.
- The paper's model column and its other figures, on short flows and on mixes of flows, are not reproduced.

## To run it again

```console
$ cargo run --release --features mimalloc --example appenzeller_2004
$ cargo run --release --features mimalloc --example appenzeller_2004 -- 100 64 80 120 1
$ sudo apt install ns2
$ ns reproductions/appenzeller-2004/ns-2.tcl 100 64 80 120 1
$ ns reproductions/appenzeller-2004/ns-2.tcl 100 64 80 120 1 Reno 0.2 1 20
```

The first prints the paper's table with margay's column and takes under a minute. The second is one run: 100 flows, 64 packets, round trips from 80 to 120 ms, seed 1. The fourth is the same run in ns-2, and the fifth takes the sender, the minimum RTO in seconds, limited transmit and the most a window may hold. A test in `tests/tcp.rs` holds three rows of margay within one point of ns-2.35's numbers in release builds.
