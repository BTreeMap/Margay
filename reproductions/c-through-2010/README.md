# TCP over a circuit that comes and goes

[c-Through](https://www.cs.princeton.edu/courses/archive/fall10/cos597B/papers/cthrough-sigcomm10.pdf) (Wang et al., SIGCOMM 2010) joins pairs of racks by optical circuits beside a packet-switched network, and moves the circuits by demand. Its Section 5.2.1 asks what a TCP flow makes of that. On its testbed the flow has the speed of a new circuit within 5 ms. When the circuit goes it loses packets, and it is back at the speed of the packet switches after a few tens of milliseconds. In margay the first takes a millisecond, and the second up to 120 ms with a window of up to 250 kB, and longer with more in flight.

## What was run

margay is `examples/c_through_2010.rs` with the preset `c-through-2010` and the program `DemandAware`: each ToR has a virtual output queue for every other rack, a controller chooses the circuits, and the packets of a rack without one go over the packet switches. One CUBIC flow runs between two hosts at 1 Gb/s in different racks. The packet switches have 100 Mb/s between the racks, the paper's 40:1. The circuit has 1 Gb/s after 10 ms without light. As in the paper it is set up and torn down in turn, here every second. The RTT is 0.2 ms without queues.

The paper does not give the buffers of its switches or the window of its receiver, and the result depends on both.

## Results

On the packet switches the flow has 95 Mb/s of payload. On a new circuit it has 950 to 953 Mb/s, from the second millisecond after light is back.

When the circuit goes, what was in flight at 1 Gb/s arrives at a rack that sends at 100 Mb/s. The table shows the time from then until the goodput since then has reached 90 Mb/s, for three windows of the receiver and three amounts that a rack holds for another.

| Window | A rack holds 128 kB | 256 kB | 512 kB |
| --- | --- | --- | --- |
| 100 kB | no loss | no loss | no loss |
| 250 kB | 119 ms | no loss | no loss |
| 500 kB | 297 ms | 294 ms | 85 ms |
| 1 MB | 334 ms | 426 ms | 410 ms |

A full queue of 256 kB is 20 ms at 100 Mb/s, so a sender hears of a loss after 20 ms and of its repair after 40.

## What this found

At first the flow had 1 to 2 Mb/s for the whole second after its circuit had gone. margay reduced its window by RFC 6937, which lets a sender in recovery send one segment more than has arrived with every ACK. Behind a queue that is full, half of the repairs were then lost again. [RFC 9937](https://www.rfc-editor.org/rfc/rfc9937.html), which replaced it in December 2025, allows the extra segment only on an ACK that acknowledges new data and shows no further loss. margay follows it now. The runs of CUBIC on the pages of [BBR](../bbr-2016/README.md) were made again.

What leaves over a new circuit overtakes what the packet switches still hold, and the sender takes that for loss. Once margay's sender took such a reduction back, as Linux does by timestamps and DSACK, the flow was slower to recover from the end of the circuit, not faster: 426 ms with a window of 1 MB and 256 kB held, where it had been 199. The window at the end of the circuit is larger, and more of it is lost.

## To run it again

```console
$ cargo run --release --features mimalloc --example c_through_2010 -- 256 500
```
