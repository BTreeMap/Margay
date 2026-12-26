# Roadmap

Nothing here has a date. The order is the order of work. Terms are defined in [design.md](design.md#terms).

## When margay can be relied on

A simulator can be relied on when it gives the results that are already known. The bar is 30 to 50 results from papers that others build on, each reproduced on margay. [reproductions](../reproductions/README.md) has results of twenty-three papers and standards so far.

A reproduction takes a claim that a paper's authors tested on a simulator or a testbed. It runs the paper's scenario on margay and reports margay's numbers beside the published ones. Where the original simulator still builds, it also reports a new run of that simulator on the same scenario. A difference is traced to its cause, and the cause is written down with the result.

Parameters that describe hardware come from sources of 2026 where such sources exist ([hardware.md](hardware.md)). The code has the values by name, and a user can replace every one.

## What 0.1.0 means

0.1.0 is the version whose interfaces are meant to last: a study written against it builds against every 0.1, and its numbers can be defended. Three things have to be true by then. The architecture is the one margay keeps. Its cost is close to what the problem requires, and the distance is measured. Its results agree with what is known, for each kind of model a study of 2026 needs. Each line below can be checked.

The kernel:

1. Done: no queue of all events. `Parallel` keeps what is pending for a node with that node and goes over the nodes in passes, and a node without events costs nothing.
2. Done: one engine on one thread and on many, and `Sequential` as the reference it is tested against.
3. Fewer events per packet-hop, where there are 1.7 and [the floor](performance.md#the-floor) takes 1.25 steps. A port whose order of departure is known at arrival, with one traffic class and ECN marking at enqueue, needs no timer: it sends the packet with the delay of its wait.
4. A run can be checkpointed: its nodes and pending events are data that can be copied and resumed. Skipping a steady state and comparing a state with an earlier one build on that ([acceleration.md](acceleration.md)).
5. Then `Node`, `Outbox`, `Inputs` and the executors are frozen.

The cost:

6. Done: a floor, the fabric of `benches/clos` written by hand.
7. One thread of margay within three times that floor at 256, 2,048 and 8,192 hosts. It is at 5.9, 6.1 and 4.1 times. What remains is traced to its cause. Three is a first figure.

The models. [design.md](design.md#what-the-models-must-carry) lists the mechanisms a study of 2026 expects and the six interfaces that carry them. Each interface carries two unlike things before it is frozen:

8. Done: host and address, with a fabric of one plane and one of several.
9. Application above the transport. Flow arrivals and a ring all-reduce are written over every transport. The ASTRA-sim binding is not.
10. Queue, buffer and link-level flow control. Strict priority with packet trimming, a shared buffer with PFC, and pFabric's queue are written. Credit-based flow control as UE 1.1 has it is not.
11. Header. HPCC's telemetry is written, where a program knows the header of one transport. CSIG of UE 1.1 is not: every packet carries the worst value of one signal along its path, and the receiver sends it back whatever the transport is. That needs a way for a host to read what switches wrote and to return it. NDP's return-to-sender is not written either.
12. Done: forwarding. ECMP, source routing, packet spraying, LetFlow, CONGA, DRILL, the schedule of a rotor network, and racks whose circuits a controller chooses by demand. All tests of the [optical circuit switch](design.md#optical-circuit-switches) hold.
13. Scenario as data: topology, workload and faults apart from the packet-level build. Not written.
14. Done: transports. Ultra Ethernet's with NSCC, RCCC and MRC's path handling, RoCEv2 with five algorithms, NDP, and TCP with Reno, CUBIC, DCTCP, Vegas and BBR.

The results:

15. Done: ten reproductions, chosen so that each interface above is exercised against a simulator we can run.
16. Every test runs on every executor and compares events, trace and checksum, as today.

The proofs:

17. The engine rests on two statements: a pass gives a node no event past its bound, and no event is sent to a node before a bound it has reached. Both are proved in Verus and checked in CI, and [design.md](design.md#proofs) says for every other step of the argument which test stands in for a proof. We have not yet run Verus on this code.

30 to 50 reproductions remain the bar for calling margay reliable. That is 1.0.

## Order of work

1. Optical circuit switches, with the same priority as Ultra Ethernet: several circuit switches side by side, and packets that cross more than one circuit. Then results over reconfiguration delays from nanoseconds to seconds.
2. What is left of Ultra Ethernet and MRC: CSIG, credit-based flow control, and the collectives of the MRC paper over RoCEv2. CSIG comes first, because everything that switches are to tell hosts, circuits to come among it, can then go the same way.
3. More published results: Homa and Swift ([reproductions](../reproductions/README.md#next)).
4. The engine, lines 3 and 4, and what [acceleration.md](acceleration.md) finds worth trying on top of it.
5. The C binding and the ASTRA-sim backend, so that a Chakra workload runs on these models.
6. Open differences in what is reproduced. NDP: return-to-sender, and the cause of the 3% difference in retransmissions. CUBIC: the 1.4% to 2.4% between margay and the function of RFC 9438. DCTCP: the 7% to 8% between margay and ns-3 in the period of the queue's sawtooth at 2 and 40 flows. The square root law: the 3% to 5% between margay and the fits in its paper. DRILL: small flows end 9% to 16% sooner than in ns-3. reTCP: without more room in the switch it gains 26 points at 16 packets, where the testbed of its paper gains few, and Vegas uses 28 points less of a circuit than there.
7. Proofs in Verus, in the order given under [Proofs](design.md#proofs), once the kernel's interface has stopped changing.
