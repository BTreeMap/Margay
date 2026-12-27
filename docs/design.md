# Design

margay is a deterministic packet-level network simulator written in Rust. A small kernel orders and delivers events and knows no network protocol. Links, ports, switches, hosts and transports are models written on top of it.

The kernel, both executors and the first models are implemented: port, switch with programs, shared buffer, PFC and credit-based flow control, optical circuit switch, host, leaf-spine and fat tree, and six transports: Ultra Ethernet's with NSCC and RCCC and the path handling of MRC, RoCEv2 with DCQCN, TIMELY, HPCC, DCTCP, PowerTCP and Swift, TCP with Reno, CUBIC, DCTCP, Vegas and BBR, NDP, Homa, and an open-loop sender. [Bindings](../bindings/README.md) let programs in C and C++ use it, ASTRA-sim among them. Measurements are in [performance.md](performance.md) and comparisons with published results in [reproductions](../reproductions/README.md).

## Terms

Each term has one meaning in the code, the documents and the trace. The simulation terms follow Fujimoto, *Parallel and Distributed Simulation Systems* (2000). The network terms follow the papers margay reproduces and the Ultra Ethernet specification.

The first table defines the simulation terms.

| Term | Meaning |
| --- | --- |
| Simulated time | Unsigned 64-bit picoseconds since the start of a run: 213 days. Wall-clock time is what the simulator itself takes. |
| Node | A unit of state with a handler for each source of events: a host, a switch or one port of it, an optical circuit switch. Each node is a logical process: it handles its events in timestamp order. |
| Edge | One direction of a link from a node to another, or to a group of nodes of which each message goes to one, with a minimum delay of at least 1 ps. Messages on an edge arrive in the order sent. |
| Event | One call of a handler of a node at one timestamp. Its source is an input given before the run, a timer the node set, or a message on an incoming edge. Each source has a type of its own. |
| Simultaneous events | Events with one timestamp at one node. The tie-breaking rule orders them by source: inputs, then timers, then edges by number, then by the order sent. |
| Executor | The program that delivers events to nodes. `Sequential` is the reference. `Parallel` is the fast one, on one thread or several. It is conservative: it never delivers an event that a later arrival could precede. |
| Pass | One round of `Parallel` over the nodes that have events. |
| Lookahead | The simulated time that a pass takes every node further. In a network whose switches run port by port, the minimum delay from one host to another. |
| Trace | The records handlers emit, in order of time and node. Every statistic is computed from it. |
| Checksum | 64 bits over the events each node received, to compare two runs. It detects accidents and is no proof of identity. |
| Packet-hop | One packet transmitted on one link: the unit in which margay reports its cost. |

The second table defines the network terms.

| Term | Meaning |
| --- | --- |
| Packet | What a port transmits. Its size is the Ethernet frame in bytes, destination address to FCS. On the wire each packet also takes a preamble of 8 bytes and an inter-frame gap (IFG) of 12. |
| Link speed | Bits per second of one direction of a link. Kept as the time of one byte, a whole number of picoseconds at every Ethernet speed from 1 Gb/s (8,000 ps) to 1.6 Tb/s (5 ps). |
| Serialization delay | Packet size plus preamble, over link speed. |
| Propagation delay | Time on the cable: 5 ns per metre. |
| Switch latency | From the last bit of a packet in to the egress queue. With cut-through from its first bits, if no port of the switch is faster than the link it came on. |
| Port | The sending end of one direction of a link, with one queue per traffic class served in strict priority, class 0 first. |
| Queue size, queue length | The bytes a queue can hold, and the bytes it holds now. |
| ECN marking | A packet with ECT is set to CE by queue length: never at Kmin or below, always above Kmax, and between them with a probability that rises from 0 to Pmax. The length is read at enqueue, as DCTCP does, or at dequeue, as Ultra Ethernet does. |
| Packet trimming | A packet that does not fit in its queue is cut to its header and queued in another traffic class, as in NDP and Ultra Ethernet. A packet is trimmable, trimmed, or trimmed at the last hop, which is the port that faces its destination host (UE 1.1 §3.6.4.4). |
| Entropy value | The field of a packet that switches hash, with its addresses, to pick one of several equal-cost next hops (ECMP). A sender that changes it for every packet sprays. With source routing the value is the number of a path instead: the numbers below the count of shortest paths name each of them once, on any topology. A sprayed connection keeps a set of entropy values (EVs) and what it knows of each path. |
| Host, address | A host is named by its number. An address names where one of its ports attaches, a switch and a port there, and is what switches route on. |
| Plane | One of several fabrics side by side that meet at hosts alone. A host has one port on each, as in the multi-plane networks of the MRC paper. |
| Flow | Payload bytes, one at least, that the application at one host sends to another host. Its size is that payload. Its id names it at its sender for the whole run. |
| Flow completion time (FCT) | From the start of a flow at its sender to the last ACK there. For the open-loop transport, to the moment its last missing packet arrives. |
| Application | What runs above the transport at a host. It starts flows, and the transport tells it when a flow it started is done with and when a flow for it has arrived in full. A workload is open-loop if its flows start at given times, and closed-loop if a flow starts when another has ended. |
| Open-loop transport | It sends each flow at link speed and gets no feedback: no ACK, no retransmission, no congestion control. |
| Load | Offered traffic of a host as a fraction of its link speed. |
| Shim, signal | A shim is what the program of a switch writes into a packet for the switches after it. A signal is what a host may read of it: the bottleneck on the path, its value and its port. |
| Circuit, matching | An optical circuit switch connects each port to at most one peer: a circuit. The set of its circuits is its matching. |
| Time slice | A part of a schedule of circuits in which all of them stay as they are. Each has routes of its own. |
| Reconfiguration delay, lock time | A new circuit carries nothing while the switch reconfigures and then while the receiver at its far end locks. |

TCP terms are those of RFC 5681, RFC 6298 and RFC 6582 (cwnd, ssthresh, MSS, RTO, duplicate ACK, fast recovery), and NDP terms those of its paper (PULL, NACK, initial window).

## Scope

margay is designed first for the networks that connect accelerators in AI training clusters. Two public documents describe how those networks work in late 2026: the [Ultra Ethernet](https://ultraethernet.org/) Specification v1.1 of October 2026 (UE 1.1 below), and the paper [Resilient AI Supercomputer Networking using MRC and SRv6](https://arxiv.org/abs/2605.04333) (the MRC paper below). Both spray the packets of one flow over many paths and recover from loss at the endpoints. A third, [Jupiter Evolving](https://storage.googleapis.com/gweb-research2023-media/pubtools/6752.pdf) (SIGCOMM 2022), describes a production datacenter network whose blocks are connected by optical circuit switches of 136 ports in place of a spine. margay gives such switches the same priority as the Ultra Ethernet transport.

The design assumes the following.

- The unit is a packet on a link. Bits and symbols are not simulated, and the physical layer appears as a packet loss rate.
- Links are wired. Each has fixed ends and a delay above zero, and delivers packets in the order sent.
- Hosts are models. No operating system, driver or application binary runs inside a simulation.
- The size to plan for is 100,000 endpoints at 800 Gb/s.

## Principles

1. A run is a function of its inputs: the topology, the models and their parameters, the traffic, the faults and one seed. The same inputs give the same events in the same order, on any number of threads.
2. One executor defines the result. A faster executor is correct when every node receives the same events in the same order. A method that changes the result is an approximation: it is written as a model and reports its error.
3. Delay is the only source of parallelism. Two events at different nodes can run in either order when the delay between the nodes exceeds the time between the events. Nothing is rolled back.
4. The kernel knows no protocol. It has nodes, edges, messages and timers. Packets, queues, headers and flow control are models.
5. A handler is pure: what it does depends on the node's state and the event, and on nothing else.
6. Every guarantee has a stated basis: proved, checked, measured or assumed.
7. Faults are inputs. A link that goes down or a loss rate is given with a time, as traffic is.
8. Cost is counted per packet-hop. An event exists only where the outcome is not already determined.
9. The trace is the result. What a run records cannot change what happens.

A new feature is a model or a program that reads the trace. A feature that needs a change to the kernel shows a fault in the kernel's design, and that is settled first.

## The kernel

A node has three handlers, for messages, timers and input events, and a type for each, so a timer that arrives on an edge cannot be written. A handler receives one event at a time. It may change the node's state, send messages on the node's outgoing edges with a delay no shorter than the edge's minimum, set timers at least 1 ps ahead, and emit trace records. It can do nothing else, and the kernel does not read what a message contains.

A node receives its events in timestamp order, and simultaneous events in the order of the tie-breaking rule. That order is fixed by what was sent, whichever thread ran first. Principle 1 follows by induction on time: every delay is at least 1 ps, so the events a node receives at time t were all sent before t, and two runs that agree before t agree on the events at t and on their order.

For example, hosts A and B each connect to switch S by 2 m of cable, and each sends a packet that reaches S at the same picosecond. S handles A's packet first on every run, because A's edge has the lower number. A simulator that breaks ties by the order in which events were scheduled gives whichever a thread scheduled first. The fixed order is repeatable and biased: the lower edge wins every tie. Inputs that would put many events on one picosecond should spread their start times with the seed.

### A run is a value

Between two calls of `run` a run is data: its nodes, their pending events and its checksums. `clone` copies it, and the copy goes on as the run would. `event` gives it one more input event, later than all that has happened, and the outcome is what it would have been with that event from the start. So a network is brought to the state of interest once, and copied for each case to compare: a link that fails, a flow more, another command to a circuit switch or to the program of a switch. A copy kept from before an interval can also run that interval again with a full trace. `tests/parallel.rs` compares copies with runs that were never copied, and in all other tests `Parallel` goes on as a copy after every stop.

### Executors

`Sequential` keeps all pending events in one binary heap and delivers the least. It is the reference of principle 2, short enough to check by reading, and it is slow.

`Parallel` is the one to use, on one thread as on many. It has no queue of all events. The messages and timers that are pending for a node are kept with that node, and the executor goes over the nodes in passes. Messages more than 16 passes ahead, which only a long link has, wait in a heap for each thread. A pass gives each node every event up to a bound, in the order of `Sequential`. The bound is safe if no event before it can still be sent to the node, which is the rule of Chandy and Misra ([Misra's 1986 survey](https://doi.org/10.1145/6462.6485) has the proof on paper, and [Proofs](#proofs) has one for these passes that a machine checks).

The bound comes from distances in the graph. Some nodes are chosen to begin, enough of them that every cycle of edges goes through one. In a network those are the hosts. The reach of a node is the minimum delay on a path to it from a node that begins, and the lookahead is the minimum delay on a path from one that begins to another or back to itself. Once all that begin have run to time t, every other node can run to t plus its reach, if those on the way to it have. Then all that begin can run to t plus the lookahead, and the next pass follows. [Lubachevsky](https://doi.org/10.1145/63238.63247) (1989) bounds a node by its distance to others in the same way, and so does Ayani, *A parallel simulation scheme based on the distance between objects* (1989).

For example, two hosts hang on one switch with 2 m of cable each. The switch latency is 250 ns, and a host acts on a packet 500 ns after its last bit. The reach of a port of the switch is 260 ns and the lookahead is 770 ns. At 800 Gb/s that is 18 packets of 4 KiB for each port in each pass, whatever the length of the other cables in the network.

This works only if no shorter cycle avoids the hosts, and a switch that is one node makes one: a packet to the next switch, and whatever that switch sends back. But the output ports of a switch have nothing to do with each other as long as queues have a size of their own. So a port is a node, and whoever sends to a switch looks up in the routes of that switch which of its ports a packet leaves at. Along shortest paths in a leaf-spine or a fat tree a packet that has come down does not go up again, so no cycle of ports is left. A switch whose queues share a buffer, that sends PFC pauses, or whose program forwards packets stays one node. The lookahead of such a network is about the delay of one link. `tests/port_by_port.rs` runs networks both ways and compares when each flow ends, each packet lost, trimmed or dropped, and the counters of each port.

A pass visits nodes cluster by cluster: what comes down to a switch, the hosts there, what leaves them for elsewhere. What a node sends inside its cluster is read a moment later, while it is still in the cache. The first part of a cluster is one step behind the rest within a pass, which changes no bound. A node with nothing pending is not visited: a calendar holds the next pass of every node that has events.

Threads have a share of the clusters each, and all wait for each other once a pass, or more often where an order within the pass demands it. A result can depend on how a model is divided into nodes, which its author chooses. It cannot depend on passes or threads, which the executor chooses.

Records are sorted by time and node before the sink sees them, once every node has run past their time. A send that breaks a rule of the kernel stops its node, the others run up to the time of the violation, and the run returns the violation `Sequential` would meet first. The executor has no unsafe code.

Optimistic execution, which runs ahead and rolls back, is left out. It needs every model to save and restore its state, and it adds the rollback to what has to be proved. Approximate acceleration is discussed in [acceleration.md](acceleration.md).

## Models

Everything a network engineer would name is a model: a port, a queue, a switch, a NIC, a transport, a workload. A node holds the state that has to change together with no delay. A host is one node. A switch is one node where its ports share something, and a node for each port where they do not. A link is two edges. It has no node and no events of its own.

Switch latency is added to the minimum delay of every edge into the switch, so it costs no event and lengthens the lookahead. Broadcom gives 250 ns for [Tomahawk Ultra](https://www.broadcom.com/products/ethernet-connectivity/switching/strataxgs/bcm78920-series), where 2 m of cable take 10 ns. What this simplifies: a switch's queues see a packet only at the end of that time.

Credit-based flow control shows why the kernel has no notion of a packet. Its credits, like the acknowledgements of link layer retry, are 8-byte control ordered sets that may go into the middle of a frame (UE 1.1 §5.2.11), and the bytes a frame takes on the wire depend on where the frame before it ended (§5.5). A kernel that counted packets or wire bytes would need a change for each. Here credits are messages on an edge of their own, and link layer retry is time that a port adds to a packet and to all behind it.

### What the models must carry

The table lists the mechanisms a study of 2026 expects to find, where each comes from, and the model interface it needs. The MRC paper and UE 1.1 were searched in full for it. HPCC's telemetry, PFC and the shared buffer were read in the ns-3 code of HPCC's authors and in htsim. Of uet-htsim, its sender and receiver, NSCC and its multipath schemes were read, and its host models were not. For Bolt, BFC, ExpressPass, DRILL, pFabric and Wormhole, the abstract and the passages a search returned were read. The rows for LetFlow, CONGA, Parsimon, m4 and Unison are from the papers as we know them and were not read again.

| Mechanism | From | Needs | State |
| --- | --- | --- | --- |
| ECN marking by threshold or with a probability that rises to Pmax, at enqueue or dequeue, off on the last hop | DCTCP, DCQCN, UE 1.1 §3.6.4.1, MRC | a marking profile per queue | written |
| Packet trimming into a higher traffic class | NDP, UE 1.1 §4.1, MRC | port | written |
| A trimmed packet that says whether the last hop trimmed it | UE 1.1 §3.6.4.4 | a port that knows a host is at its far end | written |
| In-band telemetry: each hop adds its queue length, bytes sent, timestamp and link speed | HPCC, PowerTCP | a port offers its state to the header at dequeue | written |
| CSIG: the minimum or maximum of a signal along the path in a fixed tag, such as available bandwidth | UE 1.1 §4.2 | the same, and a rate measured per port over an interval | `Csig` for available bandwidth, absolute or as a share of the link. Delay and queue depth are not written |
| Service order from the packet: remaining flow size, message priority | pFabric, Homa | a queue ordered by a rank the packet has | written |
| Packets a switch makes: return-to-sender, a congestion notice to the sender | NDP, Bolt | a program that makes a header of the transport | messages between switches are written, these two are not |
| Traffic classes that share a port by weight | NDP (headers 10:1), UE traffic classes, RoCEv2 beside TCP | queue discipline | written, as deficit round robin. It counts bytes, where NDP counts packets |
| A buffer shared by the ports of a switch, with dynamic thresholds | the switches DCQCN and HPCC are evaluated on | buffer accounting across ports | written |
| PFC: pause per priority from ingress occupancy | RoCEv2, DCQCN, HPCC | ingress accounting, control frames to the link peer, a paused class | written, but not through an optical circuit switch |
| Credit-based flow control per virtual channel | UE 1.1 §5.2 | the same with credits | written, but not through an optical circuit switch |
| Link layer retry | UE 1.1 §5.1 | a link that sends a lost packet again, and all after it | written, as the time it takes |
| Per-flow queues with backpressure hop by hop | BFC | queues assigned during the run | not written |
| Credit packets that switches rate-limit, and data that returns on the path its credit took | ExpressPass | a rate limit on a queue, and ECMP that picks one path for both directions | not written |
| ECMP on a flow hash, packet spraying by entropy value | UET, MRC, NDP | switch | written |
| Static source routes, one segment per switch (SRv6 uSID) | MRC | switch | written, as digits of the entropy value |
| Flowlet switching, and a next hop chosen from queue lengths or feedback | LetFlow, CONGA, DRILL | a forwarding policy with state and a view of the switch's ports | written |
| Routes that change: failures, circuits | Opera, Jupiter | tables by time, or messages between switches | written for circuits, over a schedule or by demand. Not for failures |
| A host on several parallel planes, 4 or 8 ports, that survives the loss of one | MRC | a host with several ports, named apart from where it attaches | written. Ultra Ethernet's transport uses every plane and leaves one when its port or the peer's fails |
| Path state per entropy value: ECN echo, retire on loss, probes | MRC, UET | transport | written |
| A window, an RTT and a loss recovery for each of several networks that take turns | TDTCP | transport, and a message from a switch to its hosts | written |
| Rate pacing, and RTO, probe and delayed-ACK timers per flow | DCQCN, Swift, HPCC, TCP | many cheap timers per host | written |
| Host latency, and a service time taken out of the RTT | Swift, Homa, UE 1.1 §3.6.4.2 | host | a constant latency is part of the delay of the link to the host. A service time is not written |
| Receiver-driven credit: PULL, grants, credits | NDP, Homa, EQDS, UET RCCC | transport | written for NDP, Homa and RCCC |
| Messages and closed-loop applications: a step starts when the last one arrived, after compute time | collectives, Chakra and ASTRA-sim, RPC | an application above the transport | written, with a ring all-reduce, and [ASTRA-sim](../bindings/README.md#astra-sim) as another |
| One scenario at several fidelities: packet-level, flow-level, a fluid background, a learned model | m4, Parsimon, control variates | topology, workload and faults as data, apart from the packet-level build | not written |
| Skipping a steady state, exactly where a state repeats | Wormhole | a copy of a run, which is written, and a fingerprint of its state relative to the present | not written |
| Partitions and threads chosen by a policy, heuristic or learned | Unison | a result that does not depend on the choice, and event counts per partition | the first holds |

Nothing in the table needs more from the kernel than nodes, edges with a minimum delay, messages in order and timers. PFC frames and credits are messages on the reverse edge, and a PFC frame waits for the packet on the wire as it does in hardware, so the order of an edge holds. What the table asks of the kernel is cost and reach: timers cheap enough for pacing, hosts with several edges, switches with 512 ports, and a run that can be copied.

The model interfaces that carried the first transports did not hold for all of these. Six change before 0.1.0, and the first five are written.

1. Host and address. A host has an id and one port per plane. An `Address` stays what it is, a switch and its port, so route tables stay one entry per switch. A flow names a destination host, and the transport picks the plane with the port it sends on.
2. Application. A host is a transport and an application above it. The transport tells the application what arrived and what it is done with, and the application starts flows and sets timers. Input events go to the application. A collective is one application, and a program behind the C interface is another. [Hosts](#hosts) describes both.
3. Queue and buffer. A port has a queue per traffic class, each in order of arrival or by rank. A switch may have a buffer that all its queues share, with dynamic thresholds, and PFC accounts in it for what came in at each port. Classes go by strict priority, and neighbouring ones that have a quantum share their place by deficit round robin.
4. Header. What a switch does with a packet goes through its program. `departs` is offered the queue length, the bytes sent and the speed of the port as a packet leaves, and writes into the header of a transport that has room for them, or into a part of its own that hosts do not see. A program that uses none of this costs nothing.
5. Forwarding. A program sees every packet and the state of all ports, keeps state of its own, and sends the packet where it wants. It can hold packets back, set timers and exchange messages with the switch at the far end of a port. [Switch programs](#switch-programs) describes it.
6. Scenario. Topology, workload and faults are data that the packet-level build reads, so that a model at another fidelity reads the same. This one is not written.

### Hosts

A host is one node with three layers: an application, a transport, and one port per plane. Each layer sees what it runs on through one interface. The application runs on its `Host`: it starts a flow of some bytes to another host, sets timers, and is told when the transport is done with a flow it started and when a flow for it has arrived in full. The transport runs on the `Nic`: it sends a packet on a port, sets timers, and reads the directory. A port sends on the `Wire`, and the program of a switch runs on the `Asic`. The application and the transport do not know the type of each other, so every application runs over every transport.

The directory is what every host knows of the network and is made once, when the network is built: the address of each port of each host, the host at each address, and the number of shortest paths from one switch with hosts to another. NDP takes the number of paths to a receiver from it, where a test had to work it out before. The count is kept for every pair of such switches, 16 MiB at 2,048 of them.

A host without an application, `()`, starts each flow at the time its input event says, whatever became of the others. One application is written. `RingAllReduce` is one member of a ring all-reduce: in each step it sends a chunk to the next member, and it begins the next step, after a compute time, once its chunk is sent and the chunk for it has arrived. With three members on one switch and the open-loop transport, four steps take four crossings of the switch and three compute times to the picosecond, and with two members over TCP a step is one segment and its ACK.

A host with one port on each of two planes sends a flow of eight sprayed packets in three slots where one port takes seven: each port sends four. The entropy value of a packet picks the plane, and what is left of it picks the path within the plane.

The ports of a host may also be in unlike networks, such as one for the hosts of a rack and one for all. RoCEv2 and Ultra Ethernet send on the ports that lead to the receiver, which the directory gives. TCP, NDP and Homa use the first port.

Each flow that a host starts has a higher id than the one before, so an id is used once. Packets and ACKs can be late, so the id of a flow that has ended still means that flow, and a second flow under it would be taken for the first. There are 2^32 ids at each sender. The host remembers the last one alone and panics on one that is not higher. A receiver keeps a flow that has arrived apart from those in progress: TCP needs only its size, to acknowledge a segment that comes again, and NDP needs nothing, since every packet comes whole once. So a packet is looked up among the flows in progress, however many have ended.

A flow has arrived when every byte of it has, and the application hears of it then, once. A lost packet that nobody sends again leaves its flow open for ever. `HostNode::unfinished_flows` counts such flows at their sender once a run has no more events.

A transport is told when the link of one of its ports goes down or comes up. Ultra Ethernet's stops using the port, and its ACKs carry a bit for each port of the receiver whose link is down, so the sender stops using that plane as well. TCP and NDP ignore the call.

What this simplifies. An application cannot cancel a flow. The open-loop transport and Homa are done with a flow when its last packet is given to a port, so they count none as unfinished: a receiver of Homa asks for what it lacks and never says that it has all.

### Congestion control

TCP's congestion control is a trait, `CongestionControl`. An algorithm is a value cloned for each flow, so a run can mix algorithms, and `Algorithm` holds the ones that are written: Reno, CUBIC, Vegas, and BBR in versions 1 and 3. The sender keeps what every algorithm shares: how losses are found and repaired, the ACK clock, delayed ACKs, pacing and the ECN echo.

An algorithm that goes by losses has two calls. `on_ack` grows cwnd when new data is acknowledged, and `reduce` gives the ssthresh after a loss. It is told the RTT of the segment acknowledged, whether the ACK has ECE, which a switch may have set, and how many bytes the ACK newly acknowledges, and how many of them may grow the window is its own rule: one segment an ACK in RFC 5681, all of them in Linux and in CUBIC above ssthresh. An algorithm that models the path has `on_delivery` instead, with a sample of the delivery rate for every ACK, and `on_loss` for every segment lost. It sets cwnd and the pacing rate itself. DCTCP reduces a window by the share of marked bytes whatever grows it, so it is a field of the sender's configuration and not an algorithm.

RoCEv2 has a trait of its own, `RateControl`: a NIC sends at a rate, and what an ACK brings back, telemetry included, is of the algorithm's own type. Ultra Ethernet's NSCC and RCCC are its profile's and have no trait.

### Switch programs

A program is to a switch what a transport is to a host. Every switch of a network runs a clone of it, with a handler for packets to forward, messages from other switches, its timers, a link that goes down or comes up, and a port that has run empty. What a switch knows goes to others in four ways. A shim travels with a packet from switch to switch, as CONGA has it. A program can make a signal of that shim: `Nic::signal` gives it to the receiver, `Nic::reply` reflects it in the answer, and the sender reads it there, whatever its transport is. CSIG works this way, and TCP hands the signal to its congestion control. A program for one kind of header can write into that header, as HPCC's telemetry does. And a message goes to the far end of a link.

A switch without a program that forwards runs its ports as nodes of their own, which is faster. LetFlow, CONGA, DRILL, the telemetry of HPCC and the tables of a rotor network are programs.

### Events per packet-hop

A packet that finds its egress port idle costs one event per hop, its arrival: the handler works out when the packet will have left and sends it. A packet that has to wait costs a second event, a timer when the port may next transmit. The second event is needed where the decision at dequeue depends on what arrives meanwhile: a packet of a higher traffic class, or the queue length for ECN marking at dequeue.

### Purity

Rust's types cannot enforce principle 5, so rules on model code support it. Model code uses integers for time and bytes, and a message has to be hashable, which a float is not. Randomness comes only from streams derived from the seed, the node and a stated purpose. Lints forbid the wall clock, the environment, hash maps with random iteration order, and thread-local state. Maps in model code are B-trees.

### Hashes and random numbers

margay hashes for three purposes. `benches/mixers.rs` is the measurement behind each choice.

- ECMP. A switch hashes both addresses of a packet and its entropy value with [RapidhashNano](https://github.com/Nicoshev/rapidhash), seeded with a salt of the switch. Such a key is three words of 64 bits. When each hash waits for the one before it takes 4.2 to 4.5 ns, XXH3-64 3.7 to 4.0, and a round of the SplitMix64 mixer for each word 9.7 to 10.7. When none waits they take 1.8 to 1.9, 1.9 to 2.1 and 2.8 to 3.0. All three spread packets evenly over 2 to 128 next hops and keep two switches in a row independent, so for ECMP alone XXH3-64 would do as well.
- The checksum, with the same hash, so that there is one to check: 8.3 to 8.9 ns for an event of ten words, where a step of SplitMix64 for each word takes 34 to 37.
- Random numbers. A stream is SplitMix64 from a start that is a function of seed, node and purpose. All streams walk one cycle of 2^64 numbers, so two of s streams that draw n numbers each overlap with a chance of about s²n/2^64: 5 in 10,000 for 10,000 streams of 10^8 numbers.

Nothing in margay today needs a hash that holds against someone who chooses its input. What does will use BLAKE3 with all 256 bits. The first such use is the identity of a run that a result publishes for others to check: the BLAKE3 of the files that describe the run.

### Faults

A fault schedule is a list of input events. The faults reported in the MRC paper are of this kind: 20% loss on one path, 0.1% and 1% random loss at every NIC, a switch that stops forwarding during a job. Random loss draws from the seed, so a run with faults repeats like any other.

A link goes down in two ways. A cable that is cut is a fault: both ends lose what they have queued and what comes meanwhile. Faults may overlap, as when a switch fails that a cut cable leads to, and the cable is whole once all of them have ended. A port that is disabled, by a command or by loss of signal, holds its packets or drops them. A later command takes the place of the one before, and no command mends a cable. In both cases the packet on the wire goes on, and pauses and credits get through all the same, because a port in hardware sends them again until they do.

`tests/port.rs` gives a port 200 random schedules of packets, commands and cuts, and compares every departure and every drop with arithmetic that reads the whole schedule ahead. `tests/outage.rs` does the same for a path on which cables and switches fail. `tests/liveness.rs` cuts cables under TCP, RoCEv2 and Ultra Ethernet and checks that every flow ends.

### Optical circuit switches

An optical circuit switch steers light. It reads no header and stores nothing. The model rests on three statements that follow from what the device is.

- The state of the switch is its matching. A packet that comes in on a port goes out on that port's peer at once. The switch has no queue, so every queue is at an end.
- A new circuit is dark for the reconfiguration delay and then the lock time. A packet is lost if any part of it crosses the switch while its circuit is dark, and the time that counts is the packet's time at the switch.
- Nothing knows the demand elsewhere without a message. A controller is a switch without hosts, whose program has cables to the racks and to the circuit switch.

In the kernel the switch is a node and its fibers are edges. The matching is state of the node, and a reconfiguration is an event the node handles. Edges stay as they were made, so the lookahead stays too. The packet switches of such a network are one node each.

A packet reaches the switch as one event, at its last bit. The switch knows the packet's size and the link speed, so it knows when the first bit came. The packet passes if its circuit was lit from the first bit to the last, and is lost otherwise, with a record in the trace.

What a reconfiguration costs is not one number. Published values differ by many orders of magnitude because they measure different intervals on different hardware: about 10 µs for the switches [Opera](https://www.usenix.org/conference/nsdi20/presentation/mellette) assumes, and on the order of an hour for a change of Jupiter's topology, which is made in stages with links drained and tested. In the model each step is a parameter of the thing that spends the time.

| Step | What spends the time | In the model |
| --- | --- | --- |
| Deciding | a controller | the time from the reports to the decision, in the program `DemandAware`. Nothing for a schedule given before the run |
| The command | the cable from the controller | a frame on a cable from `Network::management_link`, with all connections at once |
| Reconfiguring | the switch | the reconfiguration delay |
| Locking | the receiver at each end | the lock time of each fiber |
| Bringing the link up | the interface at each end | after `Network::detect_loss_of_signal` a port is down from the loss of signal until a new circuit is lit and both receivers have locked. Without it, until a time given before the run |
| Draining, and restoring routes | switches and the controller | with `DemandAware` the ToRs get a message to stop, and the command follows after a drain time. Over a schedule, routes leave a circuit a guard time before it ends |

There are two ways to use circuits. Over a schedule given before the run, `Network::routing_schedule` works out the routes of every switch for each time slice, and the program `ScheduledRouting` forwards by them, which covers Opera and RotorNet. By demand, the program `DemandAware` gives each ToR a virtual output queue for every other rack, and the ToRs report the lengths. A controller computes the matching from that demand, with an algorithm that is a parameter, and packets without a circuit go over packet switches if there are any. Helios and c-Through work this way.

A switch can also tell the hosts what it knows of the circuits, in two ways. In `examples/etalon` it holds more packets some time before a circuit comes and says so with the ECE bit of the ACKs that pass, and the sender doubles its window while the bit is set, as in [reTCP](../reproductions/retcp-2020/README.md). Both sides are written outside the library, against `Program` and `CongestionControl`. Or it sends its hosts a message when another network is there. TCP with `Config::tdns` then goes over to the window, the RTT and the loss recovery it has for that one, as in [TDTCP](../reproductions/tdtcp-2022/README.md).

The limits, the one that rules out most first. All are limits of what is written.

1. `DemandAware` has one circuit switch with one fiber to each rack, and a circuit carries packets between its two racks alone.
2. Routes do not go around a failure.
3. A host cannot attach to a circuit switch.
4. A packet through a circuit switch is acted on at its last bit, so a cut-through switch behind it sees the packet one serialization delay late.
5. A circuit switch is one node, which adds an event to every packet through it.
6. No class is lossless in a network with a circuit switch, by PFC or by credits: a port would keep the pauses and credits of a switch that it is no longer connected to.

A fiber that is cut leaves its circuit dark, and any circuit it is given meanwhile, until it is whole and the receivers have locked. The far end sees loss of signal, as when a circuit changes.

Seven tests hold against arithmetic, in `tests/circuit.rs` and `tests/demand.rs`, on every executor.

- A circuit lit for T and dark for d in turn, offered more than it carries, passes T/(T + d) of the packets when T and d are whole numbers of packet times and packets begin as the circuit is lit: 9,000 of 10,000 at 900 and 100. In general a lit time passes the packets that fit in it whole: a lit time of one and a half packets in every two passes one packet in two.
- A transfer that is k times as slow on the fixed network ends at the same time with one reconfiguration whose gap is (k - 1) times its duration on the circuit, once the fixed delays of the two paths are taken off, and one packet time later with a gap one packet time longer.
- With no reconfiguration, a run gives the trace of the same network with fixed cables.
- Once a reconfiguration that outlasts the run has begun, no packet crosses on that circuit. Packets that crossed before still arrive.
- A fiber that is cut for 100 packet times loses the packets under way until the far end has seen it, 27 at 260 ns and 10.2 ns a packet, and none after that.
- The packets hosts sent are those delivered, dropped at a port and lost at the circuit switch.
- Racks that circuits connect by demand are an input-queued switch: in 20 random scenarios each of 36 flows ends at the picosecond that a separate model of such a switch gives, with the same matchings and the same gaps.

### Presets

A value in a model comes from somewhere: a paper, a kernel, a standard, the page of a chip. `model::presets` has one module for each source, and a result names the presets it ran with.

A source has one name everywhere: the name its authors gave it, with its year for a paper and its release for software or a standard, in lower case with hyphens. `dctcp-2010` is the DCTCP paper, `linux-6.18` a kernel, `csg-htsim-841d9e7` a simulator at a commit. A paper whose subject has no name goes by its first author: `mathis-1997`. The module is that name with underscores, an example that reproduces the paper has the name too, and so does the directory of programs for other simulators under `reproductions/`.

Beside each module is a file of the same name that lists every value the module holds and where in the source it stands. A value the source does not give is margay's choice, and the file says so. A test checks that each file starts with its name and links to its source.

What differs between sources is a field and not a mode. DCTCP has four: the gain g, the initial alpha, how cwnd is reduced, and the minimum cwnd. `dctcp-2010` and `linux-6.18` differ in three of them. A preset with one field changed is a configuration without a name, and a result that uses one says which field.

## How each guarantee is established

Proved means a machine-checked proof about the Rust code that runs. Checked means the program tests the property during the run and stops if it fails. Measured means compared with something outside margay, with the difference reported. Assumed means taken on trust and listed.

| Property | Basis |
| --- | --- |
| A send respects its edge's minimum delay and order, and time does not overflow | checked on every send |
| Input is well formed | checked before the first event |
| `Sequential` delivers each node's events once, in order | assumed. It is short enough to check by reading |
| In `Parallel` no message comes late for its node | [proved](#proofs) |
| `Parallel` delivers the same sequences and the same trace | tested. Checksums and traces of both executors are compared on every scenario |
| Ports that run on their own fare as in a whole switch | tested on three networks, with every flow, loss and counter compared |
| Handlers are pure | assumed. The lints and the checksum are evidence |
| A model follows its specification | measured against the specification's text and a second implementation |
| A model matches hardware | measured against published testbed results |

### Proofs

One statement is proved: in `Parallel` no message comes late, that is, at a time its node has already passed. [Verus](https://github.com/verus-lang/verus) proves it of the functions that run, in `src/kernel/bounds.rs`, for every value of 64 bits. `proofs/verify.sh` checks the proof at a pinned release of Verus, and CI runs it. Other compilers skip what is written for Verus, so margay does not depend on it.

The argument goes over passes. A node that has had p passes has got its events before a time run(p) and none from there on. For a node that begins, run(p) is p − 1 times the lookahead. For any other its reach comes on top, and a late node, in the first part of a cluster, is one pass behind. In the pass after those a node gets events from run(p) on, so what it sends over an edge of delay d arrives at run(p) + d or later. By then the receiver has had p passes, or p + 1 if a pass visits it before the sender. So the edge is safe if run(p) + d of the sender is no less than the receiver's run after that many passes. From the third pass on both grow by one lookahead a pass, so three passes decide for all of them.

`Parallel` computes those three for every edge before a run and refuses a plan that fails. The code that makes the plan is long and full of choices, and need not be trusted: a mistake in it stops the run or makes it slower, and does not make it wrong. The table says what each step of the argument rests on.

| Step | Basis |
| --- | --- |
| Every edge of a plan is safe | checked before a run |
| Over a safe edge no message comes late, in any pass | proved |
| A pass covers the time that a message is put down for, a visit ends at the last time its pass covers, and no message is left waiting in the heap for a pass that needs it | proved of the times. The tests check the loops that use them |
| A pass visits nodes in the order of its plan, and threads exchange messages between its parts | tested: every test runs on `Sequential` and on `Parallel` with one, two and three threads, and compares events, trace and checksum |
| A visit gives a node its events in the order of `Sequential` | tested in the same way |

The proof rests on Verus and on Z3 beneath it. Verus is young, and its tracker has open reports of unsoundness, for instance in its evaluation of terms ([3088](https://github.com/verus-lang/verus/issues/3088)), in blocks that change a variable ([3035](https://github.com/verus-lang/verus/issues/3035)) and in what it assumes of maps ([3029](https://github.com/verus-lang/verus/issues/3029)). The proof uses none of that: it is arithmetic on integers, without recursion, collections or traits. The pinned release has the fix of a flaw around `Ord::max` by which a program could prove `false` ([3766](https://github.com/verus-lang/verus/issues/3766)). Two things guard against a prover that proves too much. The script also runs the theorem with `false` for its claim, and wants it refused. And unit tests try the same statements on small numbers one by one, without Verus.

What is planned next: every event is delivered once, in the order of `Sequential`, and every packet that a port accepts is transmitted, dropped with a record, or still queued. Principle 4 bounds the cost of the first, as the kernel's proof mentions no protocol and no model can break it. We found no machine-checked proof of a parallel simulation kernel in two searches.

### The checksum

Each node has a chain of 64 bits. An event makes the chain the hash of the event's timestamp, source and message with the chain as seed, and the checksum of a run is the hash of the chains in order of node. Equal checksums from two executors mean equal sequences, unless 64 bits collide by chance. It covers what was delivered to nodes, by what the `Hash` of each message, timer and input writes. It does not cover the records of a run or the state its nodes end in. Whoever chooses the events can make two runs agree, so the checksum is no identity of a run. It costs time on every event, and a run may leave it out.

### Measurement

A proof shows that code follows its model. It cannot show that the model matches a network, so models are measured. For UET the first reference is the text of UE 1.1. The second is [uet-htsim](https://github.com/ultraethernet/uet-htsim), the consortium's fork of htsim, whose README says it may differ from the specification. For hardware, the MRC paper gives testbed results for the loss experiments above. We have not yet checked that it gives every parameter a reproduction needs.

## Interfaces

A program gives the nodes, the edges and the input events, and each is checked when it is given: every edge connects two nodes that exist, every minimum delay is at least 1 ps, every input event names a node. A topology can be read from a file in the format of the HPCC authors' simulator, which ASTRA-sim's ns-3 also takes, and the flows of a run from a connection matrix of htsim.

The kernel and the models are Rust only. C and C++ are allowed in bindings that let an existing program use margay, and nowhere else. The first such program is [ASTRA-sim](https://github.com/astra-sim/astra-sim), which turns a [Chakra](https://github.com/mlcommons/chakra) trace of a training workload into messages between hosts and leaves their delivery to a network backend with four main operations: send bytes from one host to another and call back on delivery, expect a message, call back after a delay, and read the clock. [The binding](../bindings/README.md) exports those from Rust with a C ABI. The foreign code is called as the application of a host and acts for that host alone. What a program asks for between two runs becomes input events of a run that [can take them](#a-run-is-a-value). It has two costs. All hosts share the program's memory, so such a run uses one thread. The kernel also cannot see whether foreign code is pure, so repeatability is assumed there and not shown.

Models emit records, and the trace is those records in order of time and node. A run chooses which records to keep, and no handler can read that choice. The file format is not decided.

### What stays the same

From 0.1.0 on, a study that builds against 0.1.0 builds against every 0.1, if it keeps to three habits.

- A configuration starts from a preset or a constructor and names what it changes, as in `Queue { marking, ..Queue::new(size) }`. A `Config`, a `Queue`, a `Buffer`, a `Link` or a `Packet` may get another field.
- A `match` on one of margay's enums has an arm for variants to come. The compiler asks for it, except for enums that a standard has closed, such as `Ecn`.
- A pattern for a record, or for what a handler is given, ends in `..`.

A trait that a study implements, such as `Transport`, gets a new method only with a default. `Nic`, `Host`, `Asic` and `Wire` may get any, because margay alone implements them.

Results can change. A model that is corrected gives other numbers and another checksum, and the release notes say so. A paper names the version it used, and `margay = "=0.1.0"` in `Cargo.toml` pins it.

## Cost

The table shows the core time for two workloads on 100,000 endpoints at 800 Gb/s, with 4 KiB packets and four links per path, at three costs per packet-hop. ACKs are not counted.

| Cost per packet-hop | One simulated second at full load, 9.8 × 10¹² packet-hops | One transfer of 1 GB per endpoint, 9.8 × 10¹⁰ packet-hops |
| --- | --- | --- |
| 10 ns | 27 core-hours | 16 core-minutes |
| 100 ns | 270 core-hours | 2.7 core-hours |
| 1 µs | 2,700 core-hours | 27 core-hours |

Each factor of ten moves a study between minutes, hours and days. On a cloud machine with two cores margay takes 65 to 114 ns per packet-hop on one thread and 33 to 64 on two, more as the network grows. A program written by hand for one of those networks takes 13 to 25 ns ([performance.md](performance.md#the-floor)). Beside other simulators on the same traffic it takes a sixth to a quarter of the time of uet-htsim, a 16th to a 24th of that of the HPCC authors' ns-3, and a 50th to a 57th of that of ns-3.49 for TCP through one link ([reproductions](../reproductions/README.md)).

## Not decided

- The format of the trace, and one file for a whole scenario: topology, transports, workload and faults.
- Whether margay reads Chakra traces itself, which would remove the costs of the binding and repeat work ASTRA-sim has done.
