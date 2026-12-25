# Roadmap

Nothing here has a date. The order is the order of work. Terms are defined in [design.md](design.md).

## When margay can be relied on

A simulator can be relied on when it gives the results that are already known. The bar is 30 to 50 results from papers that others build on, each reproduced on margay. [reproductions.md](reproductions.md) has them: four so far. NDP is compared with htsim, DCTCP with the analysis and a testbed measurement in its paper and with ns-3, the square root law of Mathis et al. with the constants its paper derives, and the buffer sizing of Appenzeller et al. with its table and with ns-2.

A reproduction takes a claim that a paper's authors tested on ns-2, ns-3, htsim or OMNeT++. It runs the paper's scenario on margay and reports margay's numbers beside the published ones. Where the original simulator still builds, it also reports a new run of that simulator on the same scenario. A difference is traced to its cause, and the cause is written down with the result.

Parameters that describe hardware come from sources of 2026 where such sources exist: link rates, cable lengths, the time a switch takes inside, buffer sizes. [hardware.md](hardware.md) has the sources and what the models leave out, the code has the values by name, and a user can replace every one.

## Order of work

1. The classic results, in the order [reproductions.md](reproductions.md#next) gives: incast, which needs little beyond the TCP sender, then pFabric, Homa, HPCC and PowerTCP. Its network and its flow arrivals from published size distributions are written ([workloads.md](workloads.md)); its queue, its sender and completion times by flow size are not. A first run of web search flows on that network showed two things to settle before any such result: the share of marks a DCTCP sender starts from, and the time a host takes, without which a round trip holds only a few packets. For NDP: return to sender, and the cause of the 3% difference in packets sent again. For DCTCP: the 7% to 8% that remain between margay and ns-3 as it ships in the time between two cuts at 2 and 40 flows. For the square root law: the 3% to 5% between margay and the fits in its paper.
2. UET with NSCC, written from the text of UE 1.1 and compared with uet-htsim. Each difference is traced to the specification.
3. Optical circuit switches, with the same priority as UET. The switch, links that go down, and five of its six tests are written ([design.md](design.md#optical-circuit-switches)). Next, in the order of the limits listed there: routes that change during a run, then a controller node. Then the sixth test, Opera against the htsim code of its authors ([reproductions.md](reproductions.md#next)), and results over the gap of a change from nanoseconds to seconds.
4. The executors where [performance.md](performance.md) shows them weak. For the parallel one: a queue that keeps the few pending events of a part together, parts dealt to threads by which exchange the most events, and threads that stay between calls of `run`. On a fat tree of 432 hosts one thread in parts is slower than the sequential executor today. For both, to be tried and kept if they pay: events of one time handed to their nodes in order without being moved, and a queue that copies an event less on its way down the levels.
5. ns-3 on a network of many switches. The comparisons made so far are DCTCP through one link and over two bottlenecks between two switches ([reproductions.md](reproductions.md#ns-3-on-the-same-scenario)). HPCC and PowerTCP give the next two, because their authors published the ns-3 code of their results.
6. The C binding and the ASTRA-sim backend, so that a Chakra workload runs on these models.
7. Proofs in Verus, in the order given under [Proofs](design.md#proofs), once the steps above have stopped changing the kernel's interface.
8. More models, the first three in the order [hardware.md](hardware.md#what-the-models-leave-out) ranks them: a buffer shared between ports, link layer retry and credit-based flow control, the time a host takes. Then MRC, RCCC, and RoCEv2 with DCQCN and PFC, which is the baseline the MRC paper compares against.
