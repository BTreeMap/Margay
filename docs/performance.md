# Performance

On a machine with two cores, the parallel executor runs a two-tier network of 8,192 hosts 2.2 times as fast as the sequential executor on one thread and 3.5 times as fast on two. On a fat tree of 432 hosts with NDP it is 1.2 times as fast on two threads and slower on one. This page gives the measurements, the method and what we think explains them. A comparison with htsim on the same NDP flows is in [reproductions.md](reproductions.md#time-taken).

## Method

The machine is a cloud virtual machine with two cores (Intel Xeon at 2.3 GHz, 2 MiB of L2 cache per core). The build is `cargo bench` with Rust 1.100.1. Times on this machine vary by 10% to 30% between runs of the same program, so every row is the fastest of three runs.

Each benchmark runs on `Sequential`, then on `Parallel` with one thread and with two. The three give the same events in the same order ([design.md](design.md#executors)), so a row differs from its neighbours only in time.

Cache misses are counted with cachegrind, which simulates a cache: 32 KiB for the first level and 2 MiB for the last, as one core of this machine has. The counts include building the network.

## The kernel

`cargo bench --bench relay` runs `benches/relay.rs`. Nodes in a random graph pass tokens around: each node has eight outgoing edges with delays between 5 and 500 ns, and forwards every token it receives on an edge chosen at random. The number of pending events therefore stays what it was at the start. A handler draws one random number, and a token is 32 bytes.

The table shows the time per event on the sequential executor for five sizes. Each run times about 20 million events after a warm-up.

| Nodes | Pending events | ns per event |
| --- | --- | --- |
| 1,000 | 1,000 | 50 |
| 1,000 | 100,000 | 52 |
| 1,000 | 1,000,000 | 85 |
| 100,000 | 100,000 | 232 |
| 100,000 | 1,000,000 | 223 |

The cost does not grow with the number of pending events. With 1,000 nodes it stays between 50 and 85 ns from a thousand pending events to a million. The queue keeps an event in a slot chosen by the digits of its time and compares two events only when they share a picosecond. With a binary heap in its place, the network of 2,048 hosts below took 693 ns per event on the sequential executor, against 154 ns in the same session.

The cost grows with the number of nodes. With 100,000 nodes an event costs about 230 ns, more than four times the cost with 1,000. Each event touches a node, an edge and a queue slot that the event before it did not touch.

The digest costs 57 ns per event on the last row, which takes 279 ns with it.

The delays of this graph are spread evenly, so no edge is much shorter than most and no node has a single neighbour. The parallel executor finds 25 parts among 1,000 nodes and 1,518 among 100,000, and gains nothing: 58 and 218 ns per event on one thread, 51 and 214 ns on two, on the second and fifth rows.

## A network

`cargo bench --bench clos` runs `benches/clos.rs`: a two-tier network at 800 Gb/s with as many spines as hosts per leaf, 2 m cables to hosts, 50 m cables between switches, and switches that take 250 ns. Every host sends one message to a host half the network away, in frames of 4 KiB of payload, each frame on its own path. The transport is `Burst`, which sends at the rate of the line and acknowledges nothing. A packet-hop is one frame over one link, and takes 1.7 events: the arrival, a timer at the sender for one frame in four links, and a timer for about half the frames because they wait behind another at a port.

The table shows the cost per packet-hop for three sizes, about 20 million packet-hops each. The parts are the leaf switches with their hosts and the spine switches, and the window is 500 ns.

| Hosts | Switches | Executor | Parts | ns per packet-hop | Speed against sequential |
| --- | --- | --- | --- | --- | --- |
| 256 | 32 | sequential | 1 | 126 | 1 |
| 256 | 32 | parallel, 1 thread | 32 | 90 | 1.4 |
| 256 | 32 | parallel, 2 threads | 32 | 70 | 1.8 |
| 2,048 | 96 | sequential | 1 | 231 | 1 |
| 2,048 | 96 | parallel, 1 thread | 96 | 144 | 1.6 |
| 2,048 | 96 | parallel, 2 threads | 96 | 72 | 3.2 |
| 8,192 | 192 | sequential | 1 | 372 | 1 |
| 8,192 | 192 | parallel, 1 thread | 192 | 168 | 2.2 |
| 8,192 | 192 | parallel, 2 threads | 192 | 107 | 3.5 |

On the sequential executor the cost per packet-hop triples from 256 hosts to 8,192. In parts it grows by less than a factor of two, and one thread in parts is faster than the sequential executor at every size.

The gain on one thread is memory. A window of 500 ns holds about 12 frames for every port at this rate, so a part delivers hundreds of events in a row to the same few nodes, where the sequential executor moves to another node with nearly every event. In a shorter run of the network with 2,048 hosts, cachegrind counts 10.5 misses of the 2 MiB cache per event on the sequential executor and 3.4 in parts.

## A transport

`cargo bench --bench ndp` runs `benches/ndp.rs`: NDP on a fat tree of 432 hosts with htsim's network, 100 Gb/s and 1 µs a link with nothing inside a switch. Every host sends 10 MB to the host half the network away. Every edge has the same minimum delay, so the parts are the 72 edge switches with their hosts and each of the other 108 switches, and the window is 1 µs.

The table shows the time per event, for 10.6 million events.

| Executor | Parts | ns per event | Wall time, ms | Speed against sequential |
| --- | --- | --- | --- | --- |
| sequential | 1 | 112 | 1,184 | 1 |
| parallel, 1 thread | 180 | 139 | 1,467 | 0.8 |
| parallel, 2 threads | 180 | 91 | 962 | 1.2 |

Here one thread in parts is slower than the sequential executor. A window of 1 µs holds 1.4 packets of 9,000 bytes for a port at 100 Gb/s, so a part delivers about 40 events per window, and the whole network fits the cache better in one queue than in 180. Cachegrind counts fewer instructions per event in parts (672 against 710) and fewer misses of the first-level cache (9.5 against 16.9), but more misses of the 2 MiB cache (7.2 against 3.2), in a run of 1 MB a host. Most of the added misses are writes into the queues. We think the cause is that an event waiting in a small queue takes a slot and a buffer of its own, and that an event a part sends to another is copied once more.

## What follows

A study should use `Parallel` when a window holds many events of each part, which is the case for large networks and fast links, and `Sequential` otherwise. The number of parts and the window are available from `Parallel::parts` and `Parallel::window`.

With every node a part of its own and a window of 10 ns, the three sizes of the two-tier network took 22%, 31% and 42% longer than on the sequential executor. This was measured during development with the parts forced, and it is why a host shares the part of its switch.

Two changes are planned from these numbers. A queue for a part that keeps its few pending events together should remove the extra cache misses on the fat tree. Dealing parts to threads by which parts exchange the most events should reduce what two threads hand over: the parts of one pod of a fat tree are spread over both threads today. Both are in the [roadmap](roadmap.md).

The [cost table](design.md#cost) in the design has rows at 10 ns, 100 ns and 1 µs per packet-hop. On this machine the sequential executor is between the last two and moves toward the last as the network grows. The parallel executor on two threads is at 70 to 107 ns.
