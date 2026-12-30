# appenzeller-2004

Appenzeller, Keslassy and McKeown, "Sizing Router Buffers", SIGCOMM 2004, <https://doi.org/10.1145/1015467.1015499>. Read on 2026-12-25 from the [copy at Princeton](https://www.cs.princeton.edu/courses/archive/fall12/cos561/papers/buffer-sizing-sigcomm04.pdf) and the [copy of its second author](https://webee.technion.ac.il/~isaac/p/sigcomm04_sizing.pdf).

| Preset | Value | Where it stands |
| --- | --- | --- |
| `SPEED` | a byte in 51,613 ps, which is 155 Mb/s to two parts in a million | Section 5.2: an OC3 link card, switching packets at 155 Mb/s |
| `PACKET_SIZE` | 1,500 bytes | Section 5.1: packets of 1,500 or 1,000 bytes. A footnote of Section 5.2 counts in packets of 1,500 |
| `BDP_PACKETS` | 1,291 packets | Section 5.2: RTT × C "would be 1291 packets". At 155 Mb/s and 1,500 bytes that is a round trip of 100 ms, by our arithmetic. The paper does not give the round trip |
| `TABLE` | 16 rows | Section 5.2, the table of model, simulation and experiment for a Cisco GSR 12410: flows, buffer in times RTT × C/√n and in packets, and the percent of the link used |
| `MIN_RTO` | 1 s | Not in the paper. ns-2's `minrto_` became 1 s by default on 2001-05-14 ([its mailing list](https://www.isi.edu/websites/nsnam/archive/ns-users/webarch/2001/msg01999.html)), and is 0.2 s in ns-2.35. Which the paper's runs had is not known |

The paper's simulations are in ns-2 with TCP Reno and a queue that drops arrivals when it is full (Section 5.1). It gives no spread of round trips for this table, no flow start times and no length of a run, so a reproduction chooses them.
