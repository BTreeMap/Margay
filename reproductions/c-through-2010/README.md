# TCP over a circuit that comes and goes

[c-Through](https://www.cs.princeton.edu/courses/archive/fall10/cos597B/papers/cthrough-sigcomm10.pdf) (Wang et al., SIGCOMM 2010) adds optical circuits between racks to a packet-switched network and reconfigures them by demand. Section 5.2.1 of the paper asks how TCP copes. On its testbed a flow fills a new circuit within 5 ms. When the circuit goes away the flow loses packets and recovers after a few tens of milliseconds. In margay the first takes 1 ms. The second takes 85 to 132 ms where the data in flight does not fit the queue.

## Setup

One flow with Linux's CUBIC runs between 2 hosts at 1 Gb/s in different racks. The packet network has 100 Mb/s between racks, 40:1 oversubscribed as in the paper. The circuit has 1 Gb/s after a reconfiguration delay of 10 ms, and is set up and torn down every second. The base RTT is 0.2 ms. The paper does not give its switch buffers or its receive window, and the result depends on both.

margay is `examples/c_through_2010.rs` with the preset [`c-through-2010`](../../src/model/presets/c-through-2010.md) and the switch program `DemandAware`. Each ToR has a virtual output queue (VOQ) per rack, a controller computes the matching, and packets without a circuit take the packet network.

## Results

The goodput is 95 Mb/s on the packet network. On a new circuit it is 950 to 953 Mb/s from the second millisecond after the circuit is up.

When the circuit goes away, the data in flight at 1 Gb/s arrives at a rack that can only send at 100 Mb/s. The table shows how long it takes until the goodput since that moment has reached 90 Mb/s.

| Receive window | VOQ of 128 kB | 256 kB | 512 kB |
| --- | --- | --- | --- |
| 100 kB | no loss | no loss | no loss |
| 250 kB | 89 ms | no loss | no loss |
| 500 kB | 132 ms | 92 ms | 85 ms |
| 1 MB | 132 ms | 92 ms | 90 ms |

A full VOQ of 256 kB takes 20 ms to drain at 100 Mb/s, so a sender learns of a loss after 20 ms and of its repair after 40 ms. With VOQs of 128 and 256 kB the congestion window stays below 500 kB, so the last 2 rows are the same.

## What the recovery depends on

- Behind a full queue, proportional rate reduction (PRR) by RFC 6937 loses retransmissions again, because every ACK lets the sender transmit 1 segment more than was delivered. With a window of 500 kB and VOQs of 128 and 256 kB the flow is then not back at 90 Mb/s before the next circuit, a second later. It takes 132 and 92 ms as we run it. [RFC 9937](https://www.rfc-editor.org/rfc/rfc9937.html), which obsoletes it, only allows the additional segment on an ACK that advances the window and reports no further loss. margay follows RFC 9937.
- Linux adds 2 ms to the timer by which RACK finds a loss, so the next ACK usually reports it first, and the segment leaves as another has left the queue. Without the 2 ms the timer sends it into a full queue. With a window of 500 kB and a VOQ of 128 kB, 1,651 segments then leave again instead of 574, and the recovery takes 251 ms instead of 132 ms.
- Packets on a new circuit overtake those still queued in the packet network, which looks like loss to the sender. margay undoes such a window reduction, as Linux does with timestamps and DSACK. The window is then larger when the circuit goes away, and more of it is lost: 221 packets instead of 192 with a VOQ of 256 kB. The recovery takes 92 ms, and 91 ms without the undo.

## How to run

```console
$ cargo run --release --features mimalloc --example c_through_2010 -- 256 500
```
