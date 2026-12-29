# The square root law of TCP

[Mathis, Semke, Mahdavi and Ott](https://doi.org/10.1145/263932.264023) (CCR 1997) model the throughput of a long TCP flow with loss rate p as MSS/RTT × C/√p. They derive C for 4 cases (Table 1) and check the model in ns version 1. margay's flow follows the law. Its C does not depend on the segment size or the RTT, and at a loss rate of 0.01% it is 1.2% to 2.4% below the derived values. The paper's fits to its own simulations are 3% and 5% above margay, which we have not traced.

## Setup

One NewReno flow crosses one switch over 100 Gb/s links, so no queue builds up, as in Section 3.1 of the paper. The link from the sender drops either every nth packet (periodic) or each packet with probability p (random). ACKs are not dropped. The paper does not say whether its link drops them. Segments are 1,460 bytes and the RTT is 60 ms unless stated. We discard the first 50 losses and measure 400 for periodic loss and 4,000 for random loss. C is the number of segments acknowledged per RTT times √p.

margay is `examples/mathis_1997.rs` with the preset [`mathis-1997`](../../src/model/presets/mathis-1997.md).

## Results

The table shows C. With delayed ACKs the receiver acknowledges every second packet. The sender counts such an ACK once, as in the paper's derivation, or for both segments (appropriate byte counting, RFC 3465).

| Loss | Loss rate | ACK for every packet | Delayed ACKs | Delayed ACKs, byte counting |
| --- | --- | --- | --- | --- |
| Periodic | 1% | 1.076 | 0.761 | 1.043 |
| | 0.33% | 1.151 | 0.784 | 1.151 |
| | 0.1% | 1.170 | 0.809 | 1.160 |
| | 0.033% | 1.190 | 0.832 | 1.191 |
| | 0.01% | 1.205 | 0.855 | 1.205 |
| | derived in the paper | 1.22 | 0.87 | not derived |
| Random | 1% | 1.109 | 0.737 | 1.081 |
| | 0.33% | 1.219 | 0.831 | 1.204 |
| | 0.1% | 1.266 | 0.879 | 1.263 |
| | 0.033% | 1.286 | 0.900 | 1.285 |
| | 0.01% | 1.291 | 0.908 | 1.290 |
| | derived in the paper | 1.31 | 0.93 | not derived |

With segments of 536, 1,460 and 4,312 bytes and one-way delays of 3, 30 and 300 ms, C at a periodic loss of 0.1% is 1.1700 in all 9 runs.

C stays below the derived value because a real sawtooth consists of whole RTTs. For a loss every 1,000 packets the arithmetic is short. The sender has 50 segments in flight and halves its window to 25. The RTT of the retransmission sends 25, the next 25 RTTs send 25 to 49, and the RTT of the next loss sends 50. That is 1,000 packets in 27 RTTs, so C is 999/27/√1000 = 1.170. The sawtooth of the law takes 25.8 RTTs. `tests/tcp.rs` checks the 27 RTTs, the 25 segments and C.

The law does not model timeouts. margay's sender has 100 to 145 of them in 4,000 random losses at 1%, 7 to 9 at 0.1%, and at most 2 at 0.01%. With periodic loss it has none.

## Differences

- Section 3.5 of the paper fits C to its simulations of NewReno: 1.357 ± 0.055 with an ACK for every packet and 0.935 ± 0.045 with delayed ACKs. margay's 1.291 and 0.908 are 5% and 3% lower. The paper fits over many loss rates and leaves out runs with timeouts. We did not build ns version 1.
- The window has to grow in fractions of a byte. If RFC 5681's equation 3 is rounded to whole bytes, C at 0.01% drops to 1.176, since an ACK is worth only 9 bytes at a window of 160 segments.
- Not run: Tahoe, Reno, SACK and FACK, Sections 3.2 and 3.3, where queueing adds to the RTT, and the measurements on the Internet.

## How to run

```console
$ cargo run --release --features mimalloc --example mathis_1997
$ cargo run --release --features mimalloc --example mathis_1997 -- chance 1000 2 1460 30
```

The second command is a single run: random loss of 1 in 1,000, delayed ACKs, segments of 1,460 bytes and a one-way delay of 30 ms.
