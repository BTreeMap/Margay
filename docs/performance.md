# Performance

On a machine with two cores, the parallel executor runs a two-tier network of 8,192 hosts 2.0 times as fast as the sequential executor on one thread and 3.1 times as fast on two. On a fat tree of 432 hosts with NDP it is 1.3 times as fast on two threads and slower on one. This page gives the measurements, the method and what we think explains them. A comparison with htsim on the same NDP flows is in [reproductions.md](reproductions.md#time-taken).

## Method

The machine is a cloud virtual machine with two cores (Intel Xeon at 2.3 GHz, with 48 KiB of first-level data cache and 2 MiB of second-level cache per core). The build is `cargo bench` with Rust 1.100.1.

Times on this machine vary by 10% to 50% between runs of the same program, and for minutes at a time every run takes about 40% longer. What disturbs a run only adds to its time, so a row is the least of its runs: 36 for the network, 12 for the transport, 3 for the kernel. The rows of one table come from one session. Sessions differ by 10% and more, so a row says little about a row of another table.

Each benchmark runs on `Sequential`, then on `Parallel` with one thread and with two. The three give the same events in the same order ([design.md](design.md#executors)), so a row differs from its neighbours only in time.

The least of a few runs cannot show a change of a few percent, so two builds are compared in two other ways.

- Runs in turn. The two builds run one after the other a dozen times or more, so that both meet the machine in the same state, and the least and the median of each are compared (`benches/turns.sh`).
- Counts. Cachegrind counts the instructions a program runs and simulates its cache misses, the same on every run. Here it simulates the caches of one core, 48 KiB and 2 MiB. The network and the transport benchmark run once at a given size on request (`cargo bench --bench clos -- 128 64 600` for leaves, hosts at each and frames, `cargo bench --bench ndp -- 10000000` for bytes a host, and in parts with a number of threads after that). Two such runs that differ only in the length of their traffic differ by the work of that traffic, so the setup cancels (`benches/count.sh`). Both scripts end with an error, and print no number, if a run fails or prints anything but one result. `benches/test.sh` checks that.

A count of instructions is not a time. [Counting many events of one time](#many-events-at-one-time) took 31% of the instructions off a packet-hop at 8,192 hosts and 5% to 10% off its time.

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

The cost does not grow with the number of pending events. With 1,000 nodes it stays between 50 and 85 ns from a thousand pending events to a million. The queue keeps an event in a slot chosen by the digits of its time and puts events in order among themselves only when they share a picosecond. With a binary heap in its place, the network of 2,048 hosts below took 693 ns per event on the sequential executor, against 154 ns in the same session.

The cost grows with the number of nodes. With 100,000 nodes an event costs about 230 ns, more than four times the cost with 1,000. Each event touches a node, an edge and a queue slot that the event before it did not touch.

The checksum costs 57 ns per event on the last row, which takes 279 ns with it.

The delays of this graph are spread evenly, so no edge is much shorter than most and no node has a single neighbour. The parallel executor finds 25 parts among 1,000 nodes and 1,518 among 100,000, and gains nothing: 58 and 218 ns per event on one thread, 51 and 214 ns on two, on the second and fifth rows.

## A network

`cargo bench --bench clos` runs `benches/clos.rs`: a two-tier network at 800 Gb/s with as many spines as hosts per leaf, 2 m cables to hosts, 50 m cables between switches, and switches that take 250 ns. Every host sends one message to a host half the network away, in frames of 4 KiB of payload, each frame on its own path. The transport is `Burst`, which sends at the rate of the line and acknowledges nothing. A packet-hop is one frame over one link, and takes 1.7 events: the arrival, a timer at the sender for one frame in four links, and a timer for about half the frames because they wait behind another at a port.

The table shows the cost per packet-hop for three sizes, about 20 million packet-hops each. The parts are the leaf switches with their hosts and the spine switches, and the window is 500 ns.

| Hosts | Switches | Executor | Parts | ns per packet-hop | Speed against sequential |
| --- | --- | --- | --- | --- | --- |
| 256 | 32 | sequential | 1 | 110 | 1 |
| 256 | 32 | parallel, 1 thread | 32 | 82 | 1.3 |
| 256 | 32 | parallel, 2 threads | 32 | 64 | 1.7 |
| 2,048 | 96 | sequential | 1 | 218 | 1 |
| 2,048 | 96 | parallel, 1 thread | 96 | 158 | 1.4 |
| 2,048 | 96 | parallel, 2 threads | 96 | 91 | 2.4 |
| 8,192 | 192 | sequential | 1 | 341 | 1 |
| 8,192 | 192 | parallel, 1 thread | 192 | 173 | 2.0 |
| 8,192 | 192 | parallel, 2 threads | 192 | 110 | 3.1 |

On the sequential executor the cost per packet-hop triples from 256 hosts to 8,192. In parts it doubles on one thread, and one thread in parts is faster than the sequential executor at every size.

The gain on one thread is memory. A window of 500 ns holds about 12 frames for every port at this rate, so a part delivers hundreds of events in a row to the same few nodes, where the sequential executor moves to another node with nearly every event. At 2,048 hosts cachegrind counts 11.1 misses of the 2 MiB cache per event on the sequential executor and 3.1 in parts, and 20.3 misses of the first-level cache against 11.3.

### Many events at one time

Every host of this benchmark starts at time zero and the cables of a tier have one length, so hosts send in step and events crowd: at 8,192 hosts 97% of events share their picosecond with 4,096 others or more. Events of one time are delivered in order of node and source, so the queue has to put each crowd in order. It sorts up to 63 events. From 64 on it counts them, a byte of their place at a time, and then sorts among themselves those that came to one node from one source. The work per event does not grow with the crowd as long as such groups are small, as they are here. The threshold is measured: with 32 hosts sorting takes 5% fewer instructions, and with 64 hosts counting takes 4% fewer.

The table shows what a packet-hop costs on the sequential executor when every crowd is sorted and when large ones are counted.

| Hosts | Crowds | Instructions | Misses of 48 KiB | Misses of 2 MiB |
| --- | --- | --- | --- | --- |
| 256 | sorted | 1,390 | 24.5 | 4.6 |
| 256 | counted | 1,180 | 26.1 | 4.4 |
| 2,048 | sorted | 1,550 | 33.4 | 18.4 |
| 2,048 | counted | 1,152 | 34.7 | 19.0 |
| 8,192 | sorted | 1,629 | 39.4 | 23.2 |
| 8,192 | counted | 1,131 | 37.3 | 24.1 |

Counting takes 15%, 26% and 31% fewer instructions. In 14 runs of each build taken in turn, its least time is 2%, 9% and 5% below that of sorting, and its median 5%, 9% and 10%. The time falls by less than the instructions. Counting ends by moving each event, 80 bytes, to its place, and that is the one step that touches the events out of order. We think it accounts for the 0.6 and 0.9 more misses of the 2 MiB cache at the two larger sizes.

## A transport

`cargo bench --bench ndp` runs `benches/ndp.rs`: NDP on a fat tree of 432 hosts with htsim's network, 100 Gb/s and 1 µs a link with nothing inside a switch. Every host sends 10 MB to the host half the network away. Every edge has the same minimum delay, so the parts are the 72 edge switches with their hosts and each of the other 108 switches, and the window is 1 µs.

The table shows the time per event, for 10.6 million events.

| Executor | Parts | ns per event | Wall time, ms | Speed against sequential |
| --- | --- | --- | --- | --- |
| sequential | 1 | 124 | 1,315 | 1 |
| parallel, 1 thread | 180 | 152 | 1,605 | 0.8 |
| parallel, 2 threads | 180 | 94 | 990 | 1.3 |

Here one thread in parts is slower than the sequential executor. A window of 1 µs holds 1.4 packets of 9,000 bytes for a port at 100 Gb/s, so a part delivers about 40 events per window, and the whole network fits the cache better in one queue than in 180. Cachegrind counts fewer instructions per event in parts (682 against 702) and fewer misses of the first-level cache (8.7 against 14.8), but more misses of the 2 MiB cache (7.5 against 3.2). Most of the added misses are writes into the queues. We think the cause is that an event waiting in a small queue takes a slot and a buffer of its own, and that an event a part sends to another is copied once more.

## What follows

A study should use `Parallel` when a window holds many events of each part, which is the case for large networks and fast links, and `Sequential` otherwise. The number of parts and the window are available from `Parallel::parts` and `Parallel::window`.

With every node a part of its own and a window of 10 ns, the three sizes of the two-tier network took 22%, 31% and 42% longer than on the sequential executor. This was measured during development with the parts forced, and it is why a host shares the part of its switch.

Two changes are planned from these numbers. A queue for a part that keeps its few pending events together should remove the extra cache misses on the fat tree. Dealing parts to threads by which parts exchange the most events should reduce what two threads hand over: the parts of one pod of a fat tree are spread over both threads today.

Two more are to be tried. A crowd of events could go to its nodes in order without being moved. And the queue could do less with each event. An NDP event takes 702 instructions on the sequential executor, and 331 of them are the queue's: 223 to take events, 66 to file them and 43 to sort the few that share a time. An event there is 72 bytes, and we think much of that work is copying it from a slot of one level to a slot of the next. All four are in the [roadmap](roadmap.md).

The [cost table](design.md#cost) in the design has rows at 10 ns, 100 ns and 1 µs per packet-hop. On this machine the sequential executor is between the last two and moves toward the last as the network grows. The parallel executor on two threads is at 64 to 110 ns.
