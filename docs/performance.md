# Performance

margay's cost is reported per packet-hop: one packet transmitted on one link. On a leaf-spine fabric of 256 to 8,192 hosts at 800 Gb/s, one thread takes 65 to 114 ns per packet-hop and two threads take 33 to 64 ns. A program written by hand for that one fabric takes 13 to 25 ns. This page gives the measurements, the method and what we think explains them. How long margay takes beside other simulators is on the page of each [reproduction](../reproductions/README.md).

## Method

The machine is a cloud virtual machine with two cores (Intel Xeon at 2.3 GHz, with 48 KiB of first-level data cache and 2 MiB of second-level cache per core). The build is `cargo bench` with Rust 1.100.1.

Wall-clock times on this machine vary by 10% to 50% between runs of the same program, and for minutes at a time every run takes about 40% longer. What disturbs a run only adds to its time, so a row is the least of three runs or more, and the rows of one table come from one session. Sessions differ by 10% to 25%, so a row says little about a row of another table.

Each benchmark runs on `Parallel` with one thread and with two, and on `Sequential`. The three give the same events in the same order ([design.md](design.md#executors)), so a row differs from its neighbours only in time. `Sequential` is the reference that tests compare with. It is a binary heap and nothing more, and its rows say only what a plain event queue costs.

The least of a few runs cannot show a change of a few percent, so two builds are compared in two other ways.

- Runs in turn. The two builds run one after the other a dozen times or more, so that both meet the machine in the same state, and the least and the median of each are compared (`benches/turns.sh`).
- Counts. Cachegrind counts the instructions a program runs and simulates its cache misses, the same on every run, for the caches of one core. The fabric and the transport benchmark run once at a given size on request: `cargo bench --features mimalloc --bench clos -- 128 64 600 1` for leaves, hosts per leaf, packets per host and threads, and `cargo bench --features mimalloc --bench ndp -- 10000000 1` for bytes per host and threads. Two runs that differ only in the length of their traffic differ by the work of that traffic, so the setup cancels (`benches/count.sh`).

Both scripts end with an error and print no number if a run fails or prints anything but one result. `benches/test.sh` checks that.

A count of instructions is not a time. In the table below the instructions per packet-hop stay the same from 256 hosts to 8,192 and the time grows by half.

## A fabric

`cargo bench --features mimalloc --bench clos` runs `benches/clos.rs`: a leaf-spine fabric at 800 Gb/s with as many spines as hosts per leaf, 2 m cables to hosts, 50 m cables between switches, a switch latency of 250 ns, and hosts that act on a packet 500 ns after its last bit. The last number is an assumption for a NIC and the bus behind it. Every host sends one flow to the host half the fabric away, in packets of 4 KiB of payload, with a new entropy value for each packet. The transport is `OpenLoop`, which sends at link speed without feedback. A packet-hop takes 1.7 events: the arrival, a timer at the sender for one packet in four links, and a timer for about half the packets because they wait behind another at a port.

The table shows the cost per packet-hop for three sizes, about 20 million packet-hops each. The lookahead is 770 ns, the minimum delay from one host to another.

| Hosts | Switches | Nodes | One thread, ns | Two threads, ns | `Sequential`, ns |
| --- | --- | --- | --- | --- | --- |
| 256 | 32 | 1,024 | 65 | 33 | 316 |
| 2,048 | 96 | 8,192 | 95 | 42 | 843 |
| 8,192 | 192 | 32,768 | 114 | 64 | 1,693 |

Memory explains the difference. In a pass a port receives 18 packets, and its state is read into the cache once for all of them. A pass goes from leaf to leaf, so three of the four messages a packet needs are read soon after they are written. The table shows what cachegrind counts on one thread, per packet-hop, beside the executor margay had until 0.0.8. That one had an event queue for each leaf with its hosts and for each spine, and advanced them all by the delay of one link.

| Hosts | Executor | Instructions | Misses of 48 KiB | Misses of 2 MiB |
| --- | --- | --- | --- | --- |
| 256 | passes over ports | 803 | 4.0 | 2.7 |
| 2,048 | passes over ports | 796 | 4.1 | 3.0 |
| | event queues, 0.0.8 | 1,159 | 21.5 | 6.1 |
| 8,192 | passes over ports | 797 | 4.6 | 3.1 |

How much a pass holds depends on the delay from host to host. With hosts that act on a packet the moment it arrives, the lookahead is 270 ns and a port receives 6 packets in a pass. One thread then takes 89, 100 and 207 ns, where event queues took 85, 142 and 170.

## The floor

`cargo bench --features mimalloc --bench floor` runs `benches/floor.rs`: the fabric of `clos` written by hand, to measure what that workload requires on this machine. It has arrays in place of the kernel, no trait, no trace and no checksum. One direction of a link is the time its port may next transmit and a FIFO queue of the packets in flight, 24 bytes each. A port's queue is first in, first out, so a packet's departure is known when it arrives and no timer is needed: a packet takes one step at each node it meets, 1.25 steps per packet-hop. On every run the program first checks, on three small fabrics, that it delivers each flow's last packet at the picosecond margay does.

The table compares it with one thread of margay.

| Hosts | Floor, ns | margay, ns | Ratio | Floor, instructions | margay, instructions |
| --- | --- | --- | --- | --- | --- |
| 256 | 12.6 | 65 | 5.1 | 167 | 803 |
| 2,048 | 17.0 | 95 | 5.6 | 175 | 796 |
| 8,192 | 25.0 | 114 | 4.6 | 190 | 797 |

The floor is a program, not a proof of a lower bound. The number of instructions does not explain the distance: a build optimised with a profile of this benchmark has a fifth fewer and takes as long at 256 and 2,048 hosts. We think three things do.

1. Branches that depend on the data. Cachegrind's predictor misses 2.25 per packet-hop at 256 hosts. A third of them choose between the next timer and the next message of a port, and a quarter are in the sort of its messages by time.
2. A packet is 56 bytes here, and is copied into the queue of a port when it has to wait and out again. A packet in flight in the floor is 24 bytes and is written once.
3. A packet-hop takes 1.7 events where the floor takes 1.25 steps, because a port sets a timer for a packet that waits. A port with one first-in, first-out queue could send a packet as it arrives, with the delay of its wait. We estimate that this saves such a port a third, and a port with two classes nothing.

Three changes that look right make margay slower on this machine or leave it as it is. With one store for all messages of a thread, and only their keys at the nodes, there are fewer misses of the second cache in cachegrind's model and the runs take longer: messages that lie in a row are prefetched. Packets passed by pointer take more than twice as long. Instructions of the newest processors (`target-cpu=native`) change nothing.

## A transport

`cargo bench --features mimalloc --bench ndp` runs `benches/ndp.rs`: NDP on a fat tree of 432 hosts with htsim's network, 100 Gb/s and a propagation delay of 1 µs per link with no switch latency. Every host sends 10 MB to the host half the network away, 10.6 million events.

| Executor | ns per event | Wall-clock time, ms |
| --- | --- | --- |
| `Parallel`, one thread | 65 | 689 |
| `Parallel`, two threads | 40 | 418 |
| `Sequential` | 158 | 1,673 |

The event queues of 0.0.8 took 152 ns per event on one thread and 94 on two.

Ultra Ethernet on 1,024 hosts, the largest case of [reproductions/ue-1.1](../reproductions/ue-1.1/README.md), takes 1.44 s on one thread and 0.58 s on two, where the event queue of 0.0.8 took 2.37 s.

## Where passes do not help

`cargo bench --features mimalloc --bench relay` runs `benches/relay.rs`. Nodes in a random graph pass tokens around: each node has eight outgoing edges with delays between 5 and 500 ns, and forwards every token it receives on an edge chosen at random. A handler draws one random number, and a token is 32 bytes.

| Nodes | Pending events | One thread, ns per event | Two threads | `Sequential` |
| --- | --- | --- | --- | --- |
| 1,000 | 100,000 | 182 | 156 | 207 |
| 100,000 | 1,000,000 | 720 | 429 | 1,039 |

A random graph has short cycles everywhere, so a pass covers a few nanoseconds and gives a node one event or none. The event queues of 0.0.8 took 58 and 218 ns here. A packet network whose switches run port by port has no such cycles. One whose switches share a buffer or run a program that forwards is in between: its lookahead is the delay of about one link. The fat tree of [reproductions/hpcc-2019](../reproductions/hpcc-2019/README.md), with 1 µs a link, is of that kind.

A node without events is not visited. Three messages that go around in rings of four nodes take 27 ns per event among 32 nodes, 28 among 8,192 and 63 among 262,144, where it takes longer to find the next node that has one.

## A long link

`cargo bench --features mimalloc --bench long` runs `benches/long.rs`: two sites, each a switch with 16 hosts at 800 Gb/s, and one flow between them at link speed. A pass covers 770 ns, the delay between two hosts of one site, so most of the packets on a link of 1,000 km are thousands of passes ahead. The far end does not look at them before they are within 16 passes. Until then they wait in a heap, and that is what the longer rows pay for.

| Link, km | Passes ahead | ns per packet-hop |
| --- | --- | --- |
| 0 | 0 | 37 |
| 1 | 6 | 40 |
| 10 | 64 | 63 |
| 100 | 649 | 70 |
| 1,000 | 6,493 | 81 |

## What follows

Use `Parallel`, with as many threads as the machine has cores. `Parallel::lookahead` says how far a pass goes. A model that gives hosts, NICs and switches the latency they have runs faster than one that leaves it out.

The [cost table](design.md#cost) in the design has rows at 10 ns, 100 ns and 1 µs per packet-hop. margay is at the second, and the floor at the first.
