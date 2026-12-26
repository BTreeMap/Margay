# Performance

margay's cost is reported per packet-hop: one packet transmitted on one link. On a leaf-spine fabric of 256 to 8,192 hosts at 800 Gb/s, one thread takes 110 to 341 ns per packet-hop and two threads take 64 to 110 ns. A program written by hand for that one fabric takes 13 to 29 ns, so margay is 10 to 14 times above what the workload requires on this machine. This page gives the measurements, the method and what we think explains them. A comparison with htsim on the same NDP flows is in [reproductions.md](reproductions.md#time-taken).

## Method

The machine is a cloud virtual machine with two cores (Intel Xeon at 2.3 GHz, with 48 KiB of first-level data cache and 2 MiB of second-level cache per core). The build is `cargo bench` with Rust 1.100.1.

Wall-clock times on this machine vary by 10% to 50% between runs of the same program, and for minutes at a time every run takes about 40% longer. What disturbs a run only adds to its time, so a row is the least of its runs: 36 for the fabric, 12 for the transport, 3 for the kernel. The rows of one table come from one session. Sessions differ by 10% to 25%, so a row says little about a row of another table.

Each benchmark runs on `Sequential`, then on `Parallel` with one thread and with two. The three give the same events in the same order ([design.md](design.md#executors)), so a row differs from its neighbours only in time.

The least of a few runs cannot show a change of a few percent, so two builds are compared in two other ways.

- Runs in turn. The two builds run one after the other a dozen times or more, so that both meet the machine in the same state, and the least and the median of each are compared (`benches/turns.sh`).
- Counts. Cachegrind counts the instructions a program runs and simulates its cache misses, the same on every run, for the caches of one core. The fabric and the transport benchmark run once at a given size on request: `cargo bench --bench clos -- 128 64 600` for leaves, hosts per leaf and packets per host, and `cargo bench --bench ndp -- 10000000` for bytes per host, each with a number of threads after that. Two runs that differ only in the length of their traffic differ by the work of that traffic, so the setup cancels (`benches/count.sh`).

Both scripts end with an error and print no number if a run fails or prints anything but one result. `benches/test.sh` checks that.

A count of instructions is not a time. [Counting sort for simultaneous events](#simultaneous-events) took 31% of the instructions off a packet-hop at 8,192 hosts and 5% to 10% off its time.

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

The cost does not grow with the number of pending events: the event queue is a radix heap ([design.md](design.md#executors)). With a binary heap in its place, the fabric of 2,048 hosts below took 693 ns per event on the sequential executor, against 154 ns in the same session.

The cost grows with the number of nodes. With 100,000 nodes an event costs about 230 ns, more than four times the cost with 1,000. Each event touches a node, an edge and a queue slot that the event before it did not touch.

The checksum costs 57 ns per event on the last row, which takes 279 ns with it.

The delays of this graph are spread evenly, so no edge is much shorter than most and no node has a single neighbour. The parallel executor finds 25 partitions among 1,000 nodes and 1,518 among 100,000, and gains nothing: 58 and 218 ns per event on one thread, 51 and 214 ns on two, on the second and fifth rows.

## A fabric

`cargo bench --bench clos` runs `benches/clos.rs`: a leaf-spine fabric at 800 Gb/s with as many spines as hosts per leaf, 2 m cables to hosts, 50 m cables between switches, and a switch latency of 250 ns. Every host sends one flow to the host half the fabric away, in packets of 4 KiB of payload, with a new entropy value for each packet. The transport is `OpenLoop`, which sends at link speed without feedback. A packet-hop takes 1.7 events: the arrival, a timer at the sender for one packet in four links, and a timer for about half the packets because they wait behind another at a port.

The table shows the cost per packet-hop for three sizes, about 20 million packet-hops each. The partitions are the leaf switches with their hosts and the spine switches, and the lookahead is 500 ns.

| Hosts | Switches | Executor | Partitions | ns per packet-hop | Speedup |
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

On the sequential executor the cost per packet-hop triples from 256 hosts to 8,192. In partitions it doubles on one thread, and one thread in partitions is faster than the sequential executor at every size.

The gain on one thread is memory. A lookahead of 500 ns holds about 12 packets for every port at this speed, so a partition delivers hundreds of events in a row to the same few nodes, where the sequential executor moves to another node with nearly every event. At 2,048 hosts cachegrind counts 11.1 misses of the 2 MiB cache per event on the sequential executor and 3.1 in partitions, and 20.3 misses of the first-level cache against 11.3.

### Simultaneous events

Every host of this benchmark starts at time zero and the cables of a tier have one length, so hosts send in step: at 8,192 hosts 97% of events share their timestamp with 4,096 others or more. Simultaneous events are delivered in order of node and source, so the queue has to order them. It sorts up to 63. From 64 on it uses a counting sort on the bytes of node and source, and then sorts among themselves the events that came to one node from one source. The work per event does not grow with the number of simultaneous events as long as such groups are small, as they are here. The threshold is measured: with 32 hosts sorting takes 5% fewer instructions, and with 64 hosts counting takes 4% fewer.

The table shows what a packet-hop costs on the sequential executor with each method.

| Hosts | Simultaneous events | Instructions | Misses of 48 KiB | Misses of 2 MiB |
| --- | --- | --- | --- | --- |
| 256 | sorted | 1,390 | 24.5 | 4.6 |
| 256 | counting sort | 1,180 | 26.1 | 4.4 |
| 2,048 | sorted | 1,550 | 33.4 | 18.4 |
| 2,048 | counting sort | 1,152 | 34.7 | 19.0 |
| 8,192 | sorted | 1,629 | 39.4 | 23.2 |
| 8,192 | counting sort | 1,131 | 37.3 | 24.1 |

Counting sort takes 15%, 26% and 31% fewer instructions. In 14 runs of each build taken in turn, its least time is 2%, 9% and 5% below that of sorting, and its median 5%, 9% and 10%. The time falls by less than the instructions. Counting sort ends by moving each event, 80 bytes, to its place, and that is the one step that touches the events out of order. We think it accounts for the 0.6 and 0.9 more misses of the 2 MiB cache at the two larger sizes.

## The floor

`cargo bench --bench floor` runs `benches/floor.rs`: the fabric of `clos` written by hand, to measure what that workload requires on this machine. It has arrays in place of the kernel, no trait, no trace and no checksum. One direction of a link is the time its port may next transmit and a FIFO queue of the packets in flight, 24 bytes each. A port's queue is first in, first out, so a packet's departure is known when it arrives and no timer is needed: a packet takes one step at each node it meets, 1.25 steps per packet-hop. A node runs as far as the clocks of its neighbours allow, and orders its arrivals of that stretch with one sort of their timestamps. On every run the program first checks, on three small fabrics, that it delivers each flow's last packet at the picosecond margay does.

The table compares it with margay's sequential executor. The times are the least of five runs of each program taken in turn, in one session. The counts are per packet-hop, and margay's are those of the table above.

| Hosts | Floor, ns | margay, ns | Ratio | Floor, instructions | margay, instructions | Floor, misses of 48 KiB | margay, misses of 48 KiB |
| --- | --- | --- | --- | --- | --- | --- | --- |
| 256 | 13.0 | 126 | 9.7 | 164 | 1,180 | 1.4 | 26.1 |
| 2,048 | 18.7 | 243 | 13.0 | 173 | 1,152 | 1.5 | 34.7 |
| 8,192 | 29.2 | 422 | 14.4 | 181 | 1,131 | 2.7 | 37.3 |

The floor is a program, not a proof of a lower bound. A third of its instructions are the sort (114 per packet-hop remain without it), and a merge of the per-link queues, which are already in order, would need fewer.

margay runs 6 to 7 times the instructions and misses the first-level cache 14 to 23 times as often. We think four things account for the distance, the largest first.

1. One queue orders all events, so consecutive events belong to different nodes and each finds its node's state out of the cache. The floor handles hundreds of packets at one node before it moves on.
2. An event of this fabric is 80 bytes and is copied from the handler to a buffer, into the queue, between levels of the queue and out again. A packet in flight in the floor is 24 bytes and is written once.
3. A packet-hop takes 1.7 events where the floor takes 1.25 steps: margay sets a timer for a packet that waits at a port and one for each packet a host sends.
4. What a general kernel does for every event and a program for one network does not: the checks on every send, the dispatch to a handler, the trace.

The first three are what the next kernel changes ([roadmap.md](roadmap.md#what-010-means)). Its target for 0.1.0 is three times the floor on one thread.

## A transport

`cargo bench --bench ndp` runs `benches/ndp.rs`: NDP on a fat tree of 432 hosts with htsim's network, 100 Gb/s and a propagation delay of 1 µs per link with no switch latency. Every host sends 10 MB to the host half the network away. Every edge has the same minimum delay, so the partitions are the 72 edge switches with their hosts and each of the other 108 switches, and the lookahead is 1 µs.

The table shows the time per event, for 10.6 million events.

| Executor | Partitions | ns per event | Wall-clock time, ms | Speedup |
| --- | --- | --- | --- | --- |
| sequential | 1 | 124 | 1,315 | 1 |
| parallel, 1 thread | 180 | 152 | 1,605 | 0.8 |
| parallel, 2 threads | 180 | 94 | 990 | 1.3 |

Here one thread in partitions is slower than the sequential executor. A lookahead of 1 µs holds 1.4 packets of 9,000 bytes for a port at 100 Gb/s, so a partition delivers about 40 events per window, and the whole network fits the cache better in one queue than in 180. Cachegrind counts fewer instructions per event in partitions (682 against 702) and fewer misses of the first-level cache (8.7 against 14.8), but more misses of the 2 MiB cache (7.5 against 3.2). Most of the added misses are writes into the queues. We think the cause is that an event waiting in a small queue takes a slot and a buffer of its own, and that an event one partition sends another is copied once more.

An NDP event takes 702 instructions on the sequential executor, and 331 of them are the queue's: 223 to take events, 66 to file them and 43 to sort the few that are simultaneous.

## What follows

A study should use `Parallel` when a window holds many events of each partition, which is the case for large networks and fast links, and `Sequential` otherwise. The number of partitions and the lookahead are available from `Parallel::partitions` and `Parallel::lookahead`.

Idle partitions cost time as well: each window looks at every partition, for about 1.2 ns each. In the fabric of 8,192 hosts, which has 192 partitions, a single flow takes 85 ns per event in partitions on one thread and 70 ns on the sequential executor, and 64 flows take 123 and 85. In a graph made for it, 8,192 partitions of which three pass one message around with a delay of 1 ps, it takes 9.7 µs against 32 ns.

With every node a partition of its own and a lookahead of 10 ns, the three sizes of the fabric took 22%, 31% and 42% longer than on the sequential executor. This was measured during development with the partitions forced, and it is why a host shares the partition of its switch.

The [cost table](design.md#cost) in the design has rows at 10 ns, 100 ns and 1 µs per packet-hop. On this machine the sequential executor is between the last two and moves toward the last as the network grows, the parallel executor on two threads is at 64 to 110 ns, and the floor is between the first two.
