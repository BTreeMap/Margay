# The square root law

[Mathis, Semke, Mahdavi and Ott](https://doi.org/10.1145/263932.264023) (CCR 1997) give the rate of a long TCP flow that loses a share p of its packets as MSS/RTT × C/√p. They derive C for four cases (their Table 1) and check the law in ns version 1. margay's flow follows the law. Its C is the same for every segment size and round trip tried, and at one packet lost in 10,000 it is 1.3% to 2.3% below the four derived values. It stays below them because a sawtooth made of round trips is longer than the law's, which a test checks by hand. The paper's fits to its own simulations are 3% and 5% above margay's best numbers, which is not explained.

## What was run

margay is `examples/mathis_1997.rs`. One sender and one receiver attach to one switch on links of 100 Gb/s, so that nothing queues, as in the paper's Section 3.1. The link from the sender loses packets, either every nth or each with the same chance. Acknowledgements return on a link that loses nothing. The paper does not say whether its link lost acknowledgements.

The sender is NewReno as `Config::new` gives it, with a minimum RTO of 1 s at least. Segments are 1,460 bytes and a round trip is 60 ms unless stated. A run lets 50 losses pass and then measures 400 for losses every so many packets and 4,000 for losses by chance. C is the segments acknowledged in a round trip, times the root of the share of packets the link lost.

## Results

The table gives C. In the third column a receiver ACKs every second packet and the sender counts each acknowledgement once, as the paper's derivation has it. In the fourth the sender counts it for the two segments it covers (RFC 3465).

| Losses | One packet lost in | Every packet acknowledged | Every second | Every second, counted for two |
| --- | --- | --- | --- | --- |
| Every so many | derived in the paper | 1.22 | 0.87 | |
| | 100 | 1.076 | 0.761 | 1.043 |
| | 300 | 1.151 | 0.784 | 1.151 |
| | 1,000 | 1.170 | 0.809 | 1.160 |
| | 3,000 | 1.190 | 0.832 | 1.191 |
| | 10,000 | 1.205 | 0.855 | 1.205 |
| By chance | derived in the paper | 1.31 | 0.93 | |
| | 100 | 1.157 | 0.754 | 1.117 |
| | 300 | 1.229 | 0.839 | 1.216 |
| | 1,000 | 1.274 | 0.882 | 1.269 |
| | 3,000 | 1.287 | 0.902 | 1.285 |
| | 10,000 | 1.292 | 0.909 | 1.291 |

With segments of 536, 1,460 and 4,312 bytes and with 3, 30 and 300 ms each way, a loss every 1,000 packets gives a C of 1.1700 in all nine runs.

The law leaves out the times a sender RTOs. With losses by chance at one in 100, margay's sender does so 62 to 123 times in the 4,000 losses measured. At one in 1,000 it does so 6 or 7 times, and at one in 10,000 at most once. With a loss every so many packets it never does.

The law's sawtooth has no round trips in it, and a real one does. For a loss every 1,000 packets the arithmetic is short. A cut finds 50 segments unacknowledged and leaves 25. The round trip of the repair sends 25, the next 25 send 25 to 49, and the one the next loss falls in sends 50. That is 1,000 packets in 27 round trips, and C is 999/27/√1000, or 1.170. The law's own sawtooth takes 25.8. `tests/tcp.rs` checks the 27 round trips, the 25 segments and the C on every run of CI.

The paper's 0.87 and 0.93 hold for a sender that counts an acknowledgement once, however many segments it covers. Linux and ns-3 count every segment covered (`tcp_cong_avoid_ai`, `TcpLinuxReno`). Counted for two, C is within 1% of the column with every packet acknowledged from one in 300 on.

Section 3.5 of the paper fits C to its own simulations. For NewReno it gives 1.357 ± 0.055 with every packet acknowledged and 0.935 ± 0.045 with every second. margay's 1.292 and 0.909 are 5% and 3% below. The paper's fits are over runs at many shares lost, and leave out runs in which a sender timed out. We did not build ns version 1, and the difference is not traced.

This comparison found one error, which is removed. A window grew by RFC 5681's equation 3 in whole bytes, which loses half a byte with each acknowledgement, of the 9 bytes an acknowledgement is worth at 160 segments. C at one in 10,000 was 1.176. A window now keeps the part of a byte (`Increase::PerAck`), or grows by a segment once a window is acknowledged, as the RFC recommends and Linux and ns-3 do (`Increase::PerWindow`).

## Differences

- The sender is NewReno. The paper also fits Tahoe, Reno, SACK and FACK, which margay does not have.
- Sections 3.2 and 3.3 of the paper, where queues add to the round trip, and its measurements on the Internet are not reproduced.
- The share lost is counted on the sender's link, where it is the share set to within 1%.

## To run it again

```console
$ cargo run --release --features mimalloc --example mathis_1997
$ cargo run --release --features mimalloc --example mathis_1997 -- chance 1000 2 1460 30
```

The first prints the table and takes about a minute. The second prints one run: losses by chance of one packet in 1,000, every second packet acknowledged, segments of 1,460 bytes and 30 ms each way.
