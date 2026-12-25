# Roadmap

Nothing here has a date. The order is the order of work. Terms are defined in [design.md](design.md).

## When margay can be relied on

A simulator can be relied on when it gives the results that are already known. The bar is 30 to 50 results from papers that others build on, each reproduced on margay. [reproductions.md](reproductions.md) has them: four so far. NDP is compared with htsim, DCTCP with the analysis and a testbed measurement in its paper and with ns-3, the square root law of Mathis et al. with the constants its paper derives, and the buffer sizing of Appenzeller et al. with its table and with ns-2.

A reproduction takes a claim that a paper's authors tested on ns-2, ns-3, htsim or OMNeT++. It runs the paper's scenario on margay and reports margay's numbers beside the published ones. Where the original simulator still builds, it also reports a new run of that simulator on the same scenario. A difference is traced to its cause, and the cause is written down with the result.

Parameters that describe hardware come from sources of 2026 where such sources exist: link rates, cable lengths, the time a switch takes inside, buffer sizes. [hardware.md](hardware.md) has the sources and what the models leave out, the code has the values by name, and a user can replace every one.

## What 0.1.0 means

0.1.0 is the version whose interfaces are meant to last: a study written against it builds against every 0.1, and its numbers can be defended. Three things have to be true by then. The architecture is the one margay keeps. Its cost is close to what the problem requires, and the distance is measured. Its results agree with what is known, for each kind of model a study of 2026 needs. Each line below can be checked.

The kernel:

1. No queue orders all the events of a part. What comes on an edge comes in the order sent, so each node keeps its own events and runs as far as its neighbours allow. This is written, on the branch `node-major` of the development repository, and passes every test on one, two and three threads. It is not in: against the queue it takes 11% to 23% less time on NDP and 5% to 23% more on the fabric of `benches/clos`. There it misses the first-level cache a third to a half less often, runs as many instructions, and mispredicts 2.5 branches a packet-hop where the queue mispredicts 1.4. Lines 2 to 5 are what the counts say it lacks.
2. A node's timers and its input events have types of their own, apart from what crosses an edge. Today one type holds all three, so a timer that names a port is as large as a frame and is copied as one.
3. What a handler sends goes straight to where it will be taken from. Today it is copied through a buffer first.
4. What one part sends another is handed over by exchanging buffers. Today each message is copied once more.
5. One event for a packet-hop, where there are 1.7. A port that has every arrival up to a moment can work out what it sends up to that moment, marks included, without a timer for each frame. For that a node must be able to send for a moment later than the event it handles, up to its bound. Whether the kernel allows this is decided here, because it is part of the interface.
6. One engine on one thread and on many. `Sequential` stays as the definition the engine is tested against, and nothing else.
7. Then `Node`, `Outbox`, `Inputs` and the executors are frozen.

The cost:

8. A floor. The network of `benches/clos` written by hand, with arrays and no kernel, gives what that scenario requires on the machine of [performance.md](performance.md). Beside it, the lines of cache a packet-hop cannot avoid touching.
9. One thread of margay within three times that floor at each of the three sizes, with what remains traced to its cause. Three is a first figure, set before the floor is measured.

The models, so that each interface has carried two unlike things before it is frozen:

10. Port: a buffer shared between the ports of a switch, and credit-based flow control as UE 1.1 has it. Marks, trimming, loss and link state are written.
11. Switch: routes that change during a run, and a controller as a trait. With them the sixth test of the optical circuit switch.
12. Transport: UET with NSCC, beside TCP and NDP.
13. Host: the time a host takes.

The results:

14. Ten reproductions, four of them done. Among the six to come: HPCC on a network of many switches against the ns-3 code of its authors, UET against uet-htsim, and Opera against the htsim code of its authors.
15. Every test runs on every executor and compares events, trace and checksum, as today.

The proofs:

16. The engine of line 1 rests on two statements: what comes on an edge comes in the order sent, and a node that runs up to its bound has below it every event it will get. Both are proved in Verus and checked in CI, and [design.md](design.md#proofs) says for every other step of the argument which test stands in for a proof. We have not yet run Verus on this code.

30 to 50 reproductions remain the bar for calling margay reliable. That is 1.0.

The order: lines 2 to 6 with 8 first, because they change the interface every model is written against. Then 11 and 14 for Opera, 12, 10 and 13, and 16 once line 7 holds.

## Order of work

1. The classic results, in the order [reproductions.md](reproductions.md#next) gives: incast, which needs little beyond the TCP sender, then pFabric, Homa, HPCC and PowerTCP. Its network and its flow arrivals from published size distributions are written ([workloads.md](workloads.md)); its queue, its sender and completion times by flow size are not. A first run of web search flows on that network showed two things to settle before any such result: the share of marks a DCTCP sender starts from, and the time a host takes, without which a round trip holds only a few packets. For NDP: return to sender, and the cause of the 3% difference in packets sent again. For DCTCP: the 7% to 8% that remain between margay and ns-3 as it ships in the time between two cuts at 2 and 40 flows. For the square root law: the 3% to 5% between margay and the fits in its paper.
2. UET with NSCC, written from the text of UE 1.1 and compared with uet-htsim. Each difference is traced to the specification.
3. Optical circuit switches, with the same priority as UET. The switch, links that go down, and five of its six tests are written ([design.md](design.md#optical-circuit-switches)). Next, in the order of the limits listed there: routes that change during a run, then a controller node. Then the sixth test, Opera against the htsim code of its authors ([reproductions.md](reproductions.md#next)), and results over the gap of a change from nanoseconds to seconds.
4. The kernel, as [What 0.1.0 means](#what-010-means) has it in lines 1 to 9. Also: parts dealt to threads by which exchange the most events, and threads that stay between calls of `run`.
5. ns-3 on a network of many switches. The comparisons made so far are DCTCP through one link and over two bottlenecks between two switches ([reproductions.md](reproductions.md#ns-3-on-the-same-scenario)). HPCC and PowerTCP give the next two, because their authors published the ns-3 code of their results.
6. The C binding and the ASTRA-sim backend, so that a Chakra workload runs on these models.
7. Proofs in Verus, in the order given under [Proofs](design.md#proofs), once the steps above have stopped changing the kernel's interface.
8. More models, the first three in the order [hardware.md](hardware.md#what-the-models-leave-out) ranks them: a buffer shared between ports, link layer retry and credit-based flow control, the time a host takes. Then MRC, RCCC, and RoCEv2 with DCQCN and PFC, which is the baseline the MRC paper compares against.
