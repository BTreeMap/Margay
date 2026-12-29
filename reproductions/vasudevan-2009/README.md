# TCP incast

[Vasudevan et al.](https://www.pdl.cmu.edu/ftp/Storage/sigcomm147-vasudevan.pdf) (SIGCOMM 2009) show in ns-2 that the goodput of a barrier-synchronized read collapses as the number of servers grows if TCP has a minimum RTO of 200 ms, and that a minimum RTO of 1 ms prevents the collapse. margay shows both. We compare it with ns-2.35 on the same scenario. With 1 ms the goodputs differ by at most 3% with up to 16 servers and 6% with 32. With 200 ms ns-2 collapses in every run from 8 servers on, and margay from 2.

## Setup

A client requests equal parts of a 1 MB block from its servers, and the next block when all parts have arrived (Section 3.3 and Figure 2 of the paper). All links are 1 Gb/s, the RTT is 100 µs, and a switch port has 32 kB of buffer. A server responds after up to 20 µs. Each server sends its responses over one NewReno connection, which keeps its window between blocks.

margay is `examples/vasudevan_2009.rs` with the preset [`vasudevan-2009`](../../src/model/presets/vasudevan-2009.md), and ns-2 is [ns-2.tcl](ns-2.tcl). The script gives ns-2 margay's rules: every ACK is an RTT sample, the first RTO is the minimum RTO, and there is no limited transmit (RFC 3042).

## Results

The table shows the goodput in Mb/s, over 200 blocks in margay and 50 in ns-2 (5 for 128 servers and 200 ms), as ranges over 3 seeds. The payload rate of the link is 973 Mb/s.

| Servers | Minimum RTO of 200 ms, ns-2.35 | margay | 1 ms, ns-2.35 | margay | 200 µs, margay |
| --- | --- | --- | --- | --- | --- |
| 1 | 956 | 962 | 956 | 962 | 962 |
| 2 | 396 to 956 | 116 to 153 | 943 to 955 | 939 to 941 | 932 to 936 |
| 4 | 168 to 495 | 57 to 66 | 950 to 951 | 952 to 954 | 932 to 934 |
| 8 | 36 to 37 | 36 to 37 | 935 to 946 | 928 to 935 | 913 to 915 |
| 16 | 14 to 15 | 16 | 904 to 910 | 896 to 909 | 862 to 869 |
| 32 | 9 | 10 | 812 to 837 | 874 to 886 | 780 to 797 |
| 64 | 5 | 6 | 622 to 686 | 657 to 687 | 740 to 742 |
| 128 | 2 | 2 | 154 to 166 | 269 to 276 | 684 to 708 |

In the paper goodput with 200 ms drops by nearly 1 order of magnitude at 8 servers and by nearly 2 at 64 and 128. In margay it drops by 1.5 orders at 8 servers and by more than 2 at 64. With 1 ms the paper's client link is full for 8 to 16 servers, as here, and half utilized at 128, where margay has 28% and ns-2.35 16%.

With 128 servers most lose the only segment they send, several times in a row. In margay the last one gets through after 5 RTOs, which add up to 31 ms. In ns-2.35 some blocks need a sixth, and 63 ms.

Limited transmit makes the collapse with 200 ms smaller and the goodput with 1 ms lower. With ns-2's defaults, which have it but not the RTT samples, 32 servers get 22 Mb/s and 704 to 742 Mb/s.

## 2 to 4 servers

One RTO of 200 ms costs 25 times as much time as a block, so the goodput counts how many blocks have a timeout. In both simulators packet timing is deterministic, so at a full queue the packets of one flow can always find room and those of another never. In margay this hits nearly every block, in ns-2 only some. The paper adds "a random delay of up to 20 µs" without saying whether it applies to each response, as here, or to each packet. With a random delay per packet, an option of the script, ns-2 has 396 Mb/s with 2 servers, 102 with 4 and 37 with 8.

## How to run

```console
$ cargo run --release --features mimalloc --example vasudevan_2009
$ cargo run --release --features mimalloc --example vasudevan_2009 -- 16 200000 200 33000 1
$ ns reproductions/vasudevan-2009/ns-2.tcl 16 0.2 50 21 1
```
