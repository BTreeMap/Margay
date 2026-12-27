# CUBIC

[RFC 9438](https://www.rfc-editor.org/rfc/rfc9438) (Xu, Ha, Rhee, Goel and Eggert, August 2023) specifies CUBIC. Its Section 5 derives the average window of a flow that loses one packet in every 1/p: 1.054 (RTT/p)^0.75 segments, or Reno's window where that is larger. Where Reno's window is larger, margay's CUBIC has the window of margay's Reno within 4%. Where the cubic function is larger, margay follows that function from each loss to the next within 2% in time and 1% in window. Its average over 200 losses is then 6.8% and 8.0% above the RFC's figure, because the figure is a limit that the function itself approaches slowly.

## What was run

margay is `examples/rfc_9438.rs`. The model is `src/model/tcp/cubic.rs`, written from the text of the RFC in integers: bytes, microseconds and an integer cube root. One sender and one receiver attach to one switch on links of 100 Gb/s, so that nothing queues. Link delays are set so that a round trip is 100 ms or 10 ms to the picosecond, as in the RFC's Tables 1 and 2. The link from the sender loses every nth packet, which is the loss model of the RFC's derivation.

C is 0.4 and beta 0.7. Fast convergence is off, as Section 4.7 says it should be for a flow that is alone. The initial window is 10 segments and the minimum RTO 1 s. HyStart++ is not written, so slow start ends at the first loss. A run lets 50 losses pass and then measures 200. No run has a timeout.

## Results

The first table gives the average window in segments at a round trip of 100 ms, where the cubic function is above Reno's window. The third column follows the RFC's function, 0.4 (t - K)^3 + W_max, in floating point: it starts from the first window that margay measured, and takes each next W_max from the function at the moment it has sent 1/p packets.

| One packet lost in | margay | The function followed | RFC 9438, Table 1 | margay with fast convergence |
| --- | --- | --- | --- | --- |
| 10,000 | 200.2 | 205.1 | 187 | 172.4 |
| 100,000 | 1,142.3 | 1,158.8 | 1,054 | 1,005.5 |

margay is 2.4% and 1.4% below the function followed. A stage of margay's flow has one round trip of fast recovery in about 50 and 88, in which the window does not grow, and the function has none. We did not trace the difference further.

Both are above the RFC's figure. The derivation assumes that every loss finds the window the loss before it found. That window is a fixed point of the function, and the function approaches it slowly: the next W_max is W_max + 0.4 (T - K)^3, where T is the time the stage takes, so the slope at the fixed point is 1 and the distance shrinks as one over the root of the number of losses. By our arithmetic on the function alone at 100 ms and one in 100,000, a flow that begins 20% above the fixed point is 12.4% above it after 50 losses, 6.3% after 250, 3.1% after 1,000 and 0.3% after 100,000. A flow that begins 20% below is 9.7% below after 50 and 5.2% after 250. Slow start leaves a flow above. A test in `tests/tcp.rs` checks each stage against the function at a round trip of 60 ms and one packet lost in 30,000: the next loss comes within 2% of the function's time and finds a window within 1% of the function's.

With fast convergence the average is 8% and 5% below the RFC's figure. On the way down every loss finds a window below the last W_max, so every loss takes the lower W_max of Section 4.7.

The second table gives the average window where Reno's window is larger and CUBIC is to have it (Section 4.3). margay's Reno is the C measured in [the square root law](../mathis-1997/README.md) at that loss rate, which does not depend on the round trip, times the root of 1/p.

| Round trip | One packet lost in | margay's CUBIC | margay's Reno | √(1.5/p) | RFC 9438 |
| --- | --- | --- | --- | --- | --- |
| 100 ms | 100 | 10.4 | 10.8 | 12.2 | 12 |
| 100 ms | 1,000 | 37.9 | 37.0 | 38.8 | 38 |
| 10 ms | 100 | 10.4 | 10.8 | 12.2 | 12 |
| 10 ms | 1,000 | 36.8 | 37.0 | 38.7 | 38 |
| 10 ms | 10,000 | 120.8 | 120.5 | 122.3 | 120 |
| 10 ms | 100,000 | 385.4 | 385.8 | 387.3 | 379 |

At 100 ms and one in 1,000 the cubic function reaches Reno's window late in a stage, and CUBIC is 2.4% above Reno. In the other rows it is 0.1% to 4% from Reno. The RFC's 12 and 38 are √(1.5/p) rounded down, and margay's Reno is below that for the reason the section above gives.

Unit tests in `cubic.rs` check the arithmetic against the RFC's equations: K for a W_max of 1,000 segments is 9.0856 s, the window is back at W_max within a segment at 9.1 s, and after a timeout K is 0.

## Differences

- HyStart++ (RFC 9406), which the RFC says a sender should use, is not written.
- The model follows the RFC. Linux's `tcp_cubic.c` and ns-3.49's `TcpCubic` are not compared with it yet.
- The rows of the RFC's tables from one in 1,000,000 on are not run. At 100 ms a stage there takes about 38 s, and the distance from the fixed point after 250 losses would be as large as above.

## To run it again

```console
$ cargo run --release --features mimalloc --example rfc_9438
$ cargo run --release --features mimalloc --example rfc_9438 -- 100 100000
```

The first prints both tables and takes about half a minute. The second prints one run: a round trip of 100 ms and one packet in 100,000 lost.
