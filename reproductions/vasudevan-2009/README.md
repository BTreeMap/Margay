# TCP incast

[Vasudevan et al.](https://www.pdl.cmu.edu/ftp/Storage/sigcomm147-vasudevan.pdf) (SIGCOMM 2009) show in ns-2 that the goodput of a barrier-synchronized read collapses as the number of servers grows if TCP has a minimum RTO of 200 ms, and that a minimum RTO of 1 ms prevents the collapse. margay shows both. We compare it with ns-2.35 on the same scenario. With 1 ms the goodputs differ by at most 1% with up to 16 servers and 5% with 32. With 200 ms both collapse, to the same goodput from 8 servers on. With 2 and 4 servers margay has only a quarter to a third of ns-2's, because the two [break ties](#2-to-4-servers) differently.

## Setup

A client requests equal parts of a 1 MB block from its servers, and the next block when all parts have arrived (Section 3.3 and Figure 2 of the paper). All links are 1 Gb/s, the RTT is 100 µs, and a switch port has 32 kB of buffer. A server responds after up to 20 µs. Each server sends its responses over one NewReno connection, which keeps its window between blocks.

margay is `examples/vasudevan_2009.rs` with the preset [`vasudevan-2009`](../../src/model/presets/vasudevan-2009.md), and ns-2 is [ns-2.tcl](ns-2.tcl). The script gives ns-2 margay's rules: every ACK is an RTT sample, the first RTO is the minimum RTO, and there is no limited transmit (RFC 3042).

## Results

The table shows the goodput in Mb/s, over 200 blocks as ranges over 3 seeds. ns-2 has 50 blocks from 16 servers on, and 5 for 128 servers and 200 ms. The payload rate of the link is 973 Mb/s.

| Servers | Minimum RTO of 200 ms, ns-2.35 | margay | 1 ms, ns-2.35 | margay | 200 µs, margay |
| --- | --- | --- | --- | --- | --- |
| 1 | 956 | 962 | 956 | 962 | 962 |
| 2 | 648 to 772 | 166 to 181 | 952 to 954 | 952 to 953 | 935 to 937 |
| 4 | 176 to 230 | 64 to 80 | 951 to 952 | 950 to 955 | 932 to 934 |
| 8 | 36 | 35 to 36 | 929 to 935 | 928 to 935 | 912 to 915 |
| 16 | 14 to 15 | 16 | 904 to 910 | 902 to 907 | 861 to 870 |
| 32 | 9 | 10 | 812 to 837 | 858 to 873 | 781 to 794 |
| 64 | 5 | 6 | 622 to 686 | 653 to 667 | 727 to 738 |
| 128 | 2 | 2 | 154 to 166 | 268 to 276 | 654 to 705 |

In the paper goodput with 200 ms drops by nearly 1 order of magnitude at 8 servers and by nearly 2 at 64 and 128. In margay it drops by 1.4 orders at 8 servers and by more than 2 at 64. With 1 ms the paper's client link is full for 8 to 16 servers, as here, and half utilized at 128, where margay has 28% and ns-2.35 16%.

With 128 servers most lose the only segment they send, several times in a row. In margay the last one gets through after 5 RTOs, which add up to 31 ms. In ns-2.35 some blocks need a sixth, and 63 ms.

Limited transmit makes the collapse with 200 ms smaller and the goodput with 1 ms lower. With ns-2's defaults, which have it but not the RTT samples, 32 servers get 22 Mb/s and 704 to 742 Mb/s.

## 2 to 4 servers

One RTO of 200 ms costs as much time as 25 blocks, so the goodput counts timeouts. In 200 blocks with 2 servers margay has 37 to 41 of them, and ns-2 2 to 4. Nearly all in margay follow a fast retransmit whose segment was lost again, 39 of 41 with seed 1. ns-2 loses no retransmission at all.

They are lost to ties. A sender whose window has just grown has 2 packets for 1 ACK, and the second arrives at the full queue at the same moment as a packet of the other server. Only one of them finds room. margay draws which. ns-2 takes events of one time in the order in which they were scheduled, and that always puts the second packet of a pair behind. So a retransmission, which goes first, always finds room.

On a real network such packets are some time apart, in either order. The paper adds "a random delay of up to 20 µs" without saying whether it applies to each response, as here, or to each packet. With a random delay of up to 10 µs before each new packet, an option of the script, ns-2 has 250 to 276 Mb/s with 2 servers, 80 to 118 with 4 and 37 to 38 with 8.

## How to run

```console
$ cargo run --release --features mimalloc --example vasudevan_2009
$ cargo run --release --features mimalloc --example vasudevan_2009 -- 16 200000 200 33000 1
$ ns reproductions/vasudevan-2009/ns-2.tcl 16 0.2 50 21 1
$ ns reproductions/vasudevan-2009/ns-2.tcl 2 0.2 200 21 1 1e-5
```

The last command has the random delay before each packet, in seconds.
