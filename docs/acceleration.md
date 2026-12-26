# Acceleration

A full simulation of an AI fabric costs core-hours at any cost per packet-hop that a general simulator reaches ([design.md](design.md#cost)). Since 2021 a line of work has cut that cost by factors of ten to a thousand. This page sorts it by what each system leaves out, says which of it holds for a fabric that sprays packets and trims them, and says what margay does.

The numbers in the table are the authors' own, from the papers. We have run none of these systems.

## What faster simulators leave out

The first four rows leave out nothing: they process every packet, on more cores or in a better order. The others give up part of the packet-level detail and report an error for it.

| System | What it does | Speedup reported | Error reported |
| --- | --- | --- | --- |
| [DONS](https://vincen.tl/files/gao23dons.pdf) (SIGCOMM 2023) | processes packets in batches by component, one link delay at a time, so that code and data stay in the cache | 1,024 servers at 100 Gb/s for 1 s in 22 minutes on a laptop | none |
| [Unison](https://doi.org/10.1145/3627703.3629574) (EuroSys 2024) | parallel ns-3: cuts the topology into many small parts and balances them over threads | 40 with 24 cores | none |
| [UltraSim](https://arxiv.org/abs/2612.00096) (2026) | one GPU, conservative rounds, DCQCN with PFC | 4 to 82 over ns-3 on 32 threads for all-to-all among 128 to 4,096 GPUs | 0.0135% in mean FCT |
| [NSX](https://web.eecs.umich.edu/~chenang/papers/nsx-2025.pdf) (NAIC 2025) | GPUs, with NICs, links and switches in topological order | 524,288 NICs for 0.1 ms in under 2 s | the paper gives few details of its models |
| [Multiverse](https://www.usenix.org/conference/nsdi25/presentation/gui) (NSDI 2025) | one GPU, many experiments at once | 43 to 73 | within 3.0% of real training |
| [Wormhole](https://arxiv.org/abs/2602.10615) (NSDI 2026) | skips periods in which every flow keeps its rate within 5%, and reuses the transients it has seen before | 744 over ns-3 for GPT training, 510 for a mixture of experts | under 1% in FCT |
| [HyGra](https://arxiv.org/abs/2603.12671) (2026) | switches between packets and flows as the network settles | up to 15.4 | the abstract gives none |
| [Parsimon](https://www.usenix.org/conference/nsdi23/presentation/zhao-kevin) (NSDI 2023) | simulates each link alone and adds up the delays | 11 to 27 hours become 1 to 2 minutes | tail slowdown within 9% |
| [m3](https://foci.uw.edu/papers/sigcomm24-m3.pdf) (SIGCOMM 2024) | simulates sampled paths as flows, and corrects them with a learned model | up to 1,314 | 9.9% on average in p99 slowdown |
| [m4](https://arxiv.org/abs/2503.01770) (2025) | a flow-level simulator whose dynamics are a learned graph network | up to 104 | 3.7% to 7.5% on average in the FCT slowdown of a flow |
| [DeepQueueNet](https://doi.org/10.1145/3544216.3544248) (SIGCOMM 2022) | replaces devices by learned models that still see packets | nearly linear in the number of GPUs | the abstract gives no number |
| [MimicNet](https://doi.org/10.1145/3452296.3472926) (SIGCOMM 2021) | simulates one cluster of a data center and learns the others | over 100 | within 5% |

Two more change what is simulated and not how fast. [SimAI](https://www.usenix.org/conference/nsdi25/presentation/wang-xizheng-simai) (NSDI 2025) puts the training framework above ns-3, with Unison's threads. SimBricks and SplitSim connect simulators of different parts. A survey of 2026 covers the field up to learned models ([arXiv 2603.28394](https://arxiv.org/abs/2603.28394)).

## What spraying and trimming change

Ultra Ethernet and MRC spray each connection over many paths and trim packets where RoCEv2 pauses links. That takes away what the approximate systems build on, and gives something to the exact ones.

- One path per flow. Parsimon, m3 and m4 describe a flow by the links it crosses, and the authors of m4 say that theirs does not handle spraying or flowlets. A sprayed connection crosses every uplink of its leaf with a small share of its packets, and its sender reacts to all of them together.
- Independent groups of flows. Wormhole advances a group of flows that share links as soon as that group is steady. A sprayed connection shares links with all the others, so a fabric is one group, and it is steady only when all of it is. The next section measures how often that is.
- Backpressure. A PFC pause makes each link a cycle of two hops, and a buffer shared by all queues of a switch couples its ports. A fabric that trims needs neither. Its output ports form a graph in which every cycle goes through a host, and what a port does is a function of what it receives.

The third point is what margay uses. Each output port is a node, and a pass runs every node ahead by the minimum delay from host to host, where other parallel simulators advance by the minimum delay of a link ([design.md](design.md#executors)). The result is exact. The longer the hosts take to answer, the more a pass holds, and hosts are slow: a NIC and its bus take hundreds of nanoseconds. On the permutation of 1,024 hosts that [reproductions/ue-1.1](../reproductions/ue-1.1/README.md) compares with uet-htsim, one thread took 2.37 s with an event queue per rack and takes 1.44 s this way, with every flow ending at the same picosecond. Two threads take 0.58 s.

## How often a sprayed fabric is steady

`examples/ue_1_1_steady.rs` measures what a simulator could skip. 128 hosts at 800 Gb/s under a fat tree run Ultra Ethernet with NSCC. Every flow crosses the core and always has data, and a receiver has one, two or eight flows. A flow counts as steady when its rates in five windows in a row are within 5% of their mean, the bound of Wormhole. The table shows the share of windows in which one flow is steady, and in which all are at once. A base RTT is 12.3 µs.

| Flows to a receiver | One flow, windows of 1 base RTT | 4 base RTTs | 10 base RTTs | All flows, 1 base RTT | 4 base RTTs | 10 base RTTs |
| --- | --- | --- | --- | --- | --- | --- |
| 1 | 83% | 99% | 99% | 0% | 72% | 94% |
| 2 | 12% | 61% | 75% | 0% | 0% | 0% |
| 8 | 2% | 17% | 14% | 0% | 0% | 0% |

With one flow to a receiver, a run of long flows could skip most of its time once rates are taken over 50 µs or more. As soon as flows meet at a last hop, their windows under NSCC keep moving against each other, and the fabric as a whole is never steady. The flows of one receiver can be taken for a group of their own where the core is no bottleneck. Two flows are then steady together in 58% of the windows of 10 base RTTs, and eight in none.

## What the core of a sprayed fabric is worth

Spraying evens out the load on the uplinks, so a run might leave out the core and keep the packets of the first and the last link. `examples/ue_1_1_core.rs` does that with the fabric of the section above: its edge switches are joined directly, by links with the delay of the way through the core. The table shows how the flow completion times differ from those of the full run on the same flows.

| Flows | Mean | 99th percentile | Nine flows in ten | Share of the events |
| --- | --- | --- | --- | --- |
| Web search sizes at 40% load | +0.1% | +0.2% | -2.2% to +1.7% | 53% |
| Web search sizes at 80% load | +0.1% | +0.4% | -15% to +11% | 50% |
| Permutation, 100 kB each | -1.3% | -2.7% | -2.3% to -0.5% | 50% |
| Permutation, 2 MB each | -11% | -16% | -15% to -6.2% | 48% |
| Permutation, 20 MB each | -5.0% | -8.1% | -6.7% to -3.5% | 43% |
| Eight senders to a receiver, 1 MB each | -8.5% | -4.3% | -31% to +1.6% | 57% |

Half of the events go, and the time falls to between 0.35 and 0.56 of the full run's. For web search flows the mean and the tail stay. A permutation at line rate fills the core: sprayed packets meet in its queues, their marks slow NSCC down, and a run that has no core ends too early. Collectives send this way, so for training workloads the core has to stay, or something has to mark packets in its place.

## What was tried and left out

A packet's whole path can be worked out as it is sent, if each queue on the way is taken to hold only what was sent before. One event then replaces six. We wrote this for UET and compared it with the packet-level run: for 128 hosts it took a third of the time. It is wrong where it matters. A packet sent earlier over a longer way takes its place in the queue ahead of packets that reach that queue first. With 127 senders to one receiver the ports marked 1,583 packets instead of 6,174 and dropped 97 where none is dropped, because marking at dequeue depends on what arrives behind a packet. The congestion control under study reads those marks.

## Open

- Steady on average. Flows that share a last hop oscillate around their shares. A group could count as steady when the sum and the spread of its rates repeat, and not each rate by itself. The error of skipping such a time can be measured against the full run.
- A stand-in for a full core: one queue for the uplinks of a switch that marks as many packets as the queues of the core would. The load of the uplinks is known where packets enter them.
- Repetition. A collective repeats its steps. Skipping a step exactly needs the state of the network to repeat relative to the present, which random entropy values prevent and a fixed rotation over the paths allows.
- GPUs. A pass gives each port a batch of packets with no dependence between the ports of a tier, which is the shape GPU simulators work in.
