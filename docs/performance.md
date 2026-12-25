# Performance

What is measured so far is the kernel alone. No network model exists, so there is no cost per packet-hop yet.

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

## What follows

The [cost table](design.md#cost) in the design has rows at 10 ns, 100 ns and 1 µs per packet-hop. A packet-hop is one or two events plus the work of a model, so on this machine the sequential executor is between the last two rows at 100,000 nodes. Delivering a node's events in batches, as far ahead as its incoming delays allow, would touch each node once per batch. That belongs to the parallel executor in the [roadmap](roadmap.md).
