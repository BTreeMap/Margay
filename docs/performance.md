# Performance

Two things are measured here: the kernel alone, and a network of the first models, both on one small machine. A comparison with htsim on the same NDP flows is in [reproductions.md](reproductions.md#time-taken): margay takes a seventh to a quarter of htsim's time there.

## The kernel

`cargo bench` runs `benches/relay.rs`. Nodes in a random graph pass tokens around: each node has eight outgoing edges with delays between 5 and 500 ns, and forwards every token it receives on an edge chosen at random. The number of pending events therefore stays what it was at the start. A handler draws one random number, and a token is 32 bytes.

The table shows the time per event for five sizes. Each row is one run that times at least 20 million events after a warm-up.

| Nodes | Pending events | ns per event |
| --- | --- | --- |
| 1,000 | 1,000 | 55 |
| 1,000 | 100,000 | 41 |
| 1,000 | 1,000,000 | 74 |
| 100,000 | 100,000 | 183 |
| 100,000 | 1,000,000 | 193 |

The machine is a cloud virtual machine with two shared cores (Intel Xeon at 2.3 GHz, 2 MiB of L2 cache per core). The build is `cargo bench` with Rust 1.100.1. The cores are shared, and each row was run once, so the last digit is not reliable.

## What the numbers say

The cost does not grow with the number of pending events. With 1,000 nodes it stays between 41 and 74 ns from a thousand pending events to a million. The queue keeps an event in a slot chosen by the digits of its time and never compares two events of different times. A binary heap in the same executor measured 56, 252 and 1,174 ns on the first three rows.

The cost grows with the number of nodes. With 100,000 nodes an event costs about 190 ns, three to four times the cost with 1,000. We think the difference is memory: each event touches a node, an edge and a queue slot that the event before it did not touch. We have not profiled it.

The digest costs 68 ns per event on the last row, which takes 261 ns with it.

## A network

`cargo bench --bench clos` runs `benches/clos.rs`: a two-tier network at 800 Gb/s with as many spines as hosts per leaf, 2 m cables to hosts, 50 m cables between switches, and switches that take 250 ns. Every host sends one message to a host half the network away, in frames of 4 KiB of payload, each frame on its own path. The transport is `Burst`, which sends at the rate of the line and acknowledges nothing. A packet-hop is one frame over one link.

The table shows the cost per packet-hop for three sizes, on the machine above, one run each of about 20 million packet-hops.

| Hosts | Switches | Events per packet-hop | ns per packet-hop |
| --- | --- | --- | --- |
| 256 | 32 | 1.74 | 123 |
| 2,048 | 96 | 1.73 | 304 |
| 8,192 | 192 | 1.71 | 472 |

A packet-hop takes 1.7 events: the arrival, a timer at the sender for one frame in four links, and a timer for about half the frames because they wait behind another at a port. Sprayed frames collide at ports even when the network has room for all of them.

The cost per event grows from 71 ns at 256 hosts to 276 ns at 8,192, as it did for the kernel alone when nodes grew. The digest adds 50 ns per packet-hop at 2,048 hosts.

## What follows

The [cost table](design.md#cost) in the design has rows at 10 ns, 100 ns and 1 µs per packet-hop. On this machine the sequential executor is between the last two, and it moves toward the last as the network grows. Two changes are planned from this. Delivering a node's events in batches, as far ahead as its incoming delays allow, touches a node once per batch: a spine here would take about 800 frames per batch. Running nodes on several threads uses the same rule. Both are the first item of the [roadmap](roadmap.md).
