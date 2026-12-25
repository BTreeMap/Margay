# Roadmap

Nothing here has a date. The order is the order of work. Terms are defined in [design.md](design.md#terms).

## When margay can be relied on

A simulator can be relied on when it gives the results that are already known. The bar is 30 to 50 results from papers that others build on, each reproduced on margay. [reproductions.md](reproductions.md) has four so far: NDP against htsim, DCTCP against the analysis and a testbed measurement in its paper and against ns-3, the square root law of Mathis et al. against the constants its paper derives, and the buffer sizing of Appenzeller et al. against its table and ns-2.

A reproduction takes a claim that a paper's authors tested on ns-2, ns-3, htsim or OMNeT++. It runs the paper's scenario on margay and reports margay's numbers beside the published ones. Where the original simulator still builds, it also reports a new run of that simulator on the same scenario. A difference is traced to its cause, and the cause is written down with the result.

Parameters that describe hardware come from sources of 2026 where such sources exist ([hardware.md](hardware.md)). The code has the values by name, and a user can replace every one.

## What 0.1.0 means

0.1.0 is the version whose interfaces are meant to last: a study written against it builds against every 0.1, and its numbers can be defended. Three things have to be true by then. The architecture is the one margay keeps. Its cost is close to what the problem requires, and the distance is measured. Its results agree with what is known, for each kind of model a study of 2026 needs. Each line below can be checked.

The kernel:

1. No event queue inside a partition. Messages on an edge arrive in the order sent, so each edge is a FIFO queue, and a node runs as far as the clocks of its neighbours allow. This is written, on the branch `node-major` of the development repository, and passes every test on one, two and three threads. It is not merged: against the event queue it takes 11% to 23% less time on NDP and 5% to 23% more on the fabric of `benches/clos`. There it misses the first-level cache a third to a half less often, runs as many instructions, and mispredicts 2.5 branches per packet-hop where the queue mispredicts 1.4. Lines 2 to 5 are what the counts say it lacks.
2. A node's timers and its input events have types of their own, apart from what crosses an edge. Today one type holds all three, so a timer that names a port is as large as a packet and is copied as one, and a handler must ignore a timer that arrives on an edge. With three types that case cannot be written.
3. What a handler sends goes straight to the FIFO queue of its edge. Today it is copied through a buffer first.
4. What one partition sends another is handed over by exchanging buffers. Today each message is copied once more.
5. Fewer events per packet-hop, where there are 1.7 and [the floor](performance.md#the-floor) takes 1.25 steps. A port whose order of departure is known at arrival, with one traffic class and ECN marking at enqueue, needs no timer: it sends the packet with the delay of its wait. The kernel allows that today. A port with several traffic classes or marking at dequeue keeps its timer, which line 2 makes cheap.
6. One engine on one thread and on many. `Sequential` stays as the reference the engine is tested against, and nothing else.
7. Then `Node`, `Outbox`, `Inputs` and the executors are frozen.

The cost:

8. A floor: done. The fabric of `benches/clos` written by hand takes 13, 19 and 29 ns per packet-hop at 256, 2,048 and 8,192 hosts, where margay's sequential executor takes 126, 243 and 422 ns in the same session ([performance.md](performance.md#the-floor)).
9. One thread of margay within three times that floor at each of the three sizes: 39, 56 and 88 ns. What remains is traced to its cause. Three is a first figure.

The models, so that each interface has carried two unlike things before it is frozen:

10. Port: a buffer shared between the ports of a switch, PFC, and credit-based flow control as UE 1.1 has it. ECN marking, packet trimming, loss and link state are written.
11. Switch: routes that change during a run, and a controller as a trait. With them the sixth test of the optical circuit switch.
12. Transport: UET with NSCC, beside TCP and NDP.
13. Host: host latency.

The results:

14. Ten reproductions, four of them done. Among the six to come: HPCC on a fat tree against the ns-3 code of its authors, UET against uet-htsim, and Opera against the htsim code of its authors.
15. Every test runs on every executor and compares events, trace and checksum, as today.

The proofs:

16. The engine of line 1 rests on two statements: messages on an edge arrive in the order sent, and a node that runs up to its bound has every event below that bound. Both are proved in Verus and checked in CI, and [design.md](design.md#proofs) says for every other step of the argument which test stands in for a proof. We have not yet run Verus on this code.

30 to 50 reproductions remain the bar for calling margay reliable. That is 1.0.

The order: lines 2 to 6 first, because they change the interface every model is written against. Then 11 and 14 for Opera, 12, 10 and 13, and 16 once line 7 holds.

## Order of work

1. The kernel, lines 1 to 9 above. Also: partitions dealt to threads by which exchange the most events, and threads that stay between calls of `run`.
2. UET with NSCC, written from the text of UE 1.1 and compared with uet-htsim. Each difference is traced to the specification.
3. Optical circuit switches, with the same priority as UET. The switch, link state, and five of its six tests are written ([design.md](design.md#optical-circuit-switches)). Next: routes that change during a run, then a controller node. Then the sixth test, Opera against the htsim code of its authors, and results over reconfiguration delays from nanoseconds to seconds.
4. The classic results, in the order [reproductions.md](reproductions.md#next) gives: incast, then pFabric, Homa, HPCC and PowerTCP. The leaf-spine fabric of pFabric and Poisson flow arrivals from published flow size distributions are written ([workloads.md](workloads.md)). Its queue, its sender and FCT by flow size are not. A first run of web search flows on that fabric showed two things to settle first: DCTCP's initial alpha, and host latency, without which an RTT holds only a few packets.
5. Open differences in what is reproduced. NDP: return-to-sender, and the cause of the 3% difference in retransmissions. DCTCP: the 7% to 8% between margay and ns-3 in the period of the queue's sawtooth at 2 and 40 flows. The square root law: the 3% to 5% between margay and the fits in its paper.
6. ns-3 on a fabric. The comparisons made so far are DCTCP through one link and over two bottlenecks ([reproductions.md](reproductions.md#ns-3-on-the-same-scenario)). HPCC and PowerTCP give the next two, because their authors published the ns-3 code of their results.
7. The C binding and the ASTRA-sim backend, so that a Chakra workload runs on these models.
8. More models, in the order [hardware.md](hardware.md#what-the-models-leave-out) ranks them: a shared buffer, link layer retry and credit-based flow control, host latency. Then MRC, RCCC, and RoCEv2 with DCQCN and PFC, which is the baseline the MRC paper compares against.
9. Proofs in Verus, in the order given under [Proofs](design.md#proofs), once the kernel's interface has stopped changing.
