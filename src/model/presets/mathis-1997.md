# mathis-1997

Mathis, Semke, Mahdavi and Ott, "The Macroscopic Behavior of the TCP Congestion Avoidance Algorithm", Computer Communication Review 27(3), 1997, <https://doi.org/10.1145/263932.264023>. Read on 2026-12-25 from the [copy at Duke](https://courses.cs.duke.edu/fall24/compsci514/readings/mathis-tcpmodel-ccr97.pdf) and the [copy at the University of Texas](https://www.cs.utexas.edu/~lam/395t/papers/Mathis1998.pdf).

| Preset | Value | Where it stands |
| --- | --- | --- |
| `SEGMENTS` | 536, 1,460 and 4,312 bytes | Section 3.1: the segment sizes of the simulations |
| `ONE_WAY` | 3 ms to 300 ms | Section 3.1: the delay of the link, one way |
| `PERIODIC` | 1.22 and 0.87 | Table 1: C for a loss every 1/p packets, with every packet acknowledged and with every second. The square roots of 3/2 and of 3/4 |
| `RANDOM` | 1.31 and 0.93 | Table 1: C for losses by chance, in the same two cases |

The paper's law is a rate of MSS/RTT × C/√p for a share p of packets lost. Section 3.1 simulates one link whose bandwidth is more than ten times what the flow needs, in ns version 1, with a share lost between 0.00003 and 0.3. The paper does not say whether its link also loses acknowledgements. Its fits of C to those runs are in [reproductions/mathis-1997](../../../reproductions/mathis-1997/README.md#differences).
