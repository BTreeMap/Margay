# TCP incast

[Vasudevan et al.](https://www.pdl.cmu.edu/ftp/Storage/sigcomm147-vasudevan.pdf) (SIGCOMM 2009) show in ns-2 that the goodput of a barrier-synchronized read collapses as the number of servers grows if TCP has a minimum RTO of 200 ms, and that a minimum RTO of 1 ms prevents the collapse. margay shows both. We compare it with ns-2.35 on the same scenario. With 1 ms both use more than 90% of the client's link with up to 16 servers. With 200 ms ns-2 collapses in every run from 8 servers on, and margay from 2.

## Setup

A client requests equal parts of a 1 MB block from its servers, and the next block when all parts have arrived (Section 3.3 and Figure 2 of the paper). All links are 1 Gb/s, the RTT is 100 µs, and a switch port has 32 kB of buffer. A server responds after up to 20 µs. Each server sends its responses over one NewReno connection, which keeps its window between blocks.

margay is `examples/vasudevan_2009.rs` with the preset [`vasudevan-2009`](../../src/model/presets/vasudevan-2009.md), and ns-2 is [ns-2.tcl](ns-2.tcl).

## Results

The table shows the goodput in Mb/s, over 200 blocks in margay and 50 in ns-2, as ranges over 3 seeds. The payload rate of the link is 973 Mb/s.

| Servers | Minimum RTO of 200 ms, ns-2.35 | margay | 1 ms, ns-2.35 | margay | 200 µs, margay |
| --- | --- | --- | --- | --- | --- |
| 1 | 956 | 962 | 956 | 962 | 962 |
| 2 | 200 to 491 | 67 to 68 | 945 to 954 | 911 to 938 | 908 |
| 4 | 397 to 956 | 41 to 42 | 952 to 953 | 931 to 941 | 919 to 921 |
| 8 | 64 to 70 | 30 to 31 | 948 to 954 | 918 to 921 | 909 to 912 |
| 16 | 35 to 37 | 17 | 893 to 915 | 909 to 914 | 857 to 867 |
| 32 | 22 | 10 | 704 to 742 | 855 to 870 | 784 to 796 |
| 64 | 9 | 6 | 450 to 489 | 710 to 722 | 736 to 745 |
| 128 | not completed in 12 minutes | 2 | not completed in 12 minutes | 271 to 274 | 670 to 690 |

In the paper goodput with 200 ms drops by nearly 1 order of magnitude at 8 servers and by nearly 2 at 64 and 128. In margay it drops by 1.5 orders at 8 servers and by more than 2 at 64. With 1 ms the paper's client link is full for 8 to 16 servers, as here, and half utilized at 128, where margay has 27%.

## 2 to 4 servers

One RTO of 200 ms costs 25 times as much time as a block, so the goodput counts how many blocks have a timeout. In both simulators packet timing is deterministic, so at a full queue the packets of one flow can always find room and those of another never. In margay this hits nearly every block, in ns-2 only some. The paper adds "a random delay of up to 20 µs" without saying whether it applies to each response, as here, or to each packet. With a random delay per packet, an option of the script, ns-2 has 394 Mb/s with 2 servers, 126 with 4 and 44 with 8.

## How to run

```console
$ cargo run --release --features mimalloc --example vasudevan_2009
$ cargo run --release --features mimalloc --example vasudevan_2009 -- 16 200000 200 33000 1
$ ns reproductions/vasudevan-2009/ns-2.tcl 16 0.2 50 21 1
```
