# Roadmap

Nothing here has a date. The order is the order of work. Terms are defined in [design.md](design.md#terms).

## When margay can be relied on

A simulator can be relied on when it gives the results that are already known. The bar is 30 to 50 results from papers that others build on, each reproduced on margay. [reproductions](../reproductions/README.md) has seven so far: Ultra Ethernet with NSCC against uet-htsim, MRC against the measurements in its paper, NDP against htsim, DCTCP against the analysis and a testbed measurement in its paper and against ns-3, the square root law of Mathis et al. against the constants its paper derives, CUBIC against the window function and the tables of RFC 9438, and the buffer sizing of Appenzeller et al. against its table and ns-2.

A reproduction takes a claim that a paper's authors tested on ns-2, ns-3, htsim or OMNeT++. It runs the paper's scenario on margay and reports margay's numbers beside the published ones. Where the original simulator still builds, it also reports a new run of that simulator on the same scenario. A difference is traced to its cause, and the cause is written down with the result.

Parameters that describe hardware come from sources of 2026 where such sources exist ([hardware.md](hardware.md)). The code has the values by name, and a user can replace every one.

## What 0.1.0 means

0.1.0 is the version whose interfaces are meant to last: a study written against it builds against every 0.1, and its numbers can be defended. Three things have to be true by then. The architecture is the one margay keeps. Its cost is close to what the problem requires, and the distance is measured. Its results agree with what is known, for each kind of model a study of 2026 needs. Each line below can be checked.

The kernel:

1. No event queue inside a partition. Messages on an edge arrive in the order sent, so each edge is a FIFO queue, and a node runs as far as the clocks of its neighbours allow. This is written, on the branch `node-major` of the development repository, and passes every test on one, two and three threads. It is not merged: against the event queue it takes 11% to 23% less time on NDP and 5% to 23% more on the fabric of `benches/clos`. There it misses the first-level cache a third to a half less often, runs as many instructions, and mispredicts 2.5 branches per packet-hop where the queue mispredicts 1.4. Lines 2 to 5 are what the counts say it lacks. It also looks at every node in every window, so its cost grows with the nodes that are idle. An engine that runs node by node has to know which nodes have work: with 8,192 nodes of which three are active, an event may cost no more than twice what it costs with 32.
2. A node's messages, timers and input events have types of their own and a handler each: done in the interface, and every pinned checksum held across the change when the new types were hashed as the old one was. The event queue still stores all three as one type, so a timer that names a port is as large as a packet and is copied as one. Line 1 ends that.
3. What a handler sends goes straight to the FIFO queue of its edge. Today it is copied through a buffer first.
4. What one partition sends another is handed over by exchanging buffers. Today each message is copied once more.
5. Fewer events per packet-hop, where there are 1.7 and [the floor](performance.md#the-floor) takes 1.25 steps. A port whose order of departure is known at arrival, with one traffic class and ECN marking at enqueue, needs no timer: it sends the packet with the delay of its wait. The kernel allows that today. A port with several traffic classes or marking at dequeue keeps its timer, which line 2 makes cheap.
6. One engine on one thread and on many. `Sequential` stays as the reference the engine is tested against, and nothing else.
7. A run can be checkpointed: its nodes and pending events are data that can be copied and resumed. Skipping a steady state and comparing a state with an earlier one build on that, outside the kernel.
8. Then `Node`, `Outbox`, `Inputs` and the executors are frozen.

The cost:

9. A floor: done. The fabric of `benches/clos` written by hand takes 13, 19 and 29 ns per packet-hop at 256, 2,048 and 8,192 hosts, where margay's sequential executor takes 126, 243 and 422 ns in the same session ([performance.md](performance.md#the-floor)).
10. One thread of margay within three times that floor at each of the three sizes: 39, 56 and 88 ns. What remains is traced to its cause. Three is a first figure.

The models. [design.md](design.md#what-the-models-must-carry) lists the mechanisms a study of 2026 expects and the six interfaces that change for them. Each interface carries two unlike things before it is frozen:

11. Host and address: done. A host has an id and one port per plane, and a directory gives every host the addresses and the path counts. It carries a single-plane fabric and a fabric of several planes, where the open-loop sender uses all of them. MRC leaves a plane when a port of either host fails.
12. Application above the transport: done. It carries open-loop flow arrivals and a ring all-reduce whose steps wait for each other, over the open-loop sender, TCP and NDP alike. The ASTRA-sim binding is not written.
13. Queue, buffer and link-level flow control. It carries strict priority with packet trimming, PFC with a shared buffer, pFabric's queue, and credit-based flow control as UE 1.1 has it.
14. Header: per-hop signals, rank and replies. It carries HPCC's telemetry and NDP's return-to-sender.
15. Forwarding policy, and routes that change during a run. It carries ECMP, source routing and flowlets, and with a controller trait the sixth test of the optical circuit switch.
16. Scenario as data: topology, workload and faults apart from the packet-level build.
17. Transports: UET with NSCC and MRC's path handling, done, and DCQCN, beside TCP and NDP. Host latency. TCP's congestion control is a trait, done, and carries Reno and CUBIC. Pacing, a rate sample per ACK and SACK, which BBR needs, are not written.

The results:

18. Ten reproductions, seven of them done, chosen so that each interface above is exercised against a simulator we can run. htsim has HPCC, DCQCN with PFC, Swift and EQDS beside NDP. uet-htsim has NSCC. The ns-3 code of the HPCC authors has HPCC, DCQCN, TIMELY and DCTCP on one fat tree. The htsim code of the Opera authors has Opera.
19. Every test runs on every executor and compares events, trace and checksum, as today.

The proofs:

20. The engine of line 1 rests on two statements: messages on an edge arrive in the order sent, and a node that runs up to its bound has every event below that bound. Both are proved in Verus and checked in CI, and [design.md](design.md#proofs) says for every other step of the argument which test stands in for a proof. We have not yet run Verus on this code.

30 to 50 reproductions remain the bar for calling margay reliable. That is 1.0.

The order: lines 2 to 6 and 11 to 12 first, because they change the interfaces every model is written against. Then 13 with DCQCN and PFC, 17 with NSCC, 14 with HPCC, 15 with Opera, and 20 once line 8 holds.

## Order of work

1. The kernel, lines 1 to 10 above, and the host with several ports and the application, lines 11 and 12. Also: partitions dealt to threads by which exchange the most events, and threads that stay between calls of `run`.
2. What is left of Ultra Ethernet: receiver credit (RCCC), CSIG, credit-based flow control and link layer retry. UET with NSCC is done, compared with uet-htsim, and MRC on top of it is compared with the measurements in its paper.
3. Optical circuit switches, with the same priority as UET. The switch, link state, and five of its six tests are written ([design.md](design.md#optical-circuit-switches)). Next: routes that change during a run, then a controller node. Then the sixth test, Opera against the htsim code of its authors, and results over reconfiguration delays from nanoseconds to seconds.
4. The classic results, in the order [reproductions](../reproductions/README.md#next) gives: incast, then pFabric, Homa, HPCC and PowerTCP. The leaf-spine fabric of pFabric and Poisson flow arrivals from published flow size distributions are written ([workloads.md](workloads.md)). Its queue, its sender and FCT by flow size are not. A first run of web search flows on that fabric showed two things to settle first: DCTCP's initial alpha, and host latency, without which an RTT holds only a few packets.
5. Congestion control for TCP, by the signal each algorithm reads ([reproductions](../reproductions/README.md#next)): Vegas, then BBR and BBRv3, and CUBIC against ns-3 and Linux.
6. Open differences in what is reproduced. NDP: return-to-sender, and the cause of the 3% difference in retransmissions. CUBIC: the 1.4% to 2.4% between margay and the function of RFC 9438. DCTCP: the 7% to 8% between margay and ns-3 in the period of the queue's sawtooth at 2 and 40 flows. The square root law: the 3% to 5% between margay and the fits in its paper.
7. ns-3 on a fabric. The comparisons made so far are DCTCP through one link and over two bottlenecks ([reproductions/dctcp-2010](../reproductions/dctcp-2010/README.md#ns-3-on-the-same-scenario)). HPCC and PowerTCP give the next two, because their authors published the ns-3 code of their results.
8. The C binding and the ASTRA-sim backend, so that a Chakra workload runs on these models.
9. More models, in the order [hardware.md](hardware.md#what-the-models-leave-out) ranks them: a shared buffer, link layer retry and credit-based flow control, host latency. Then RoCEv2 with DCQCN and PFC, which is the baseline the MRC paper compares against.
10. Proofs in Verus, in the order given under [Proofs](design.md#proofs), once the kernel's interface has stopped changing.
