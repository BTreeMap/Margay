# TCP incast

A client that reads a block from many servers at once overflows the port in front of it, and a server that loses the end of what it sent waits for its RTO while all others wait for it. [Vasudevan et al.](https://www.pdl.cmu.edu/ftp/Storage/sigcomm147-vasudevan.pdf) (SIGCOMM 2009) show in ns-2 and on clusters that the goodput then collapses, and that a minimum RTO near the RTT cures it. Both hold in margay and in a new run on ns-2.35.

## What was run

margay is `examples/vasudevan_2009.rs` with the preset `vasudevan-2009`, and ns-2 is [ns-2.tcl](ns-2.tcl). As in the paper's Section 3.3, a client asks its servers for equal parts of a block of 1 MB, and for the next block once all parts have arrived. All links have 1 Gb/s, the RTT is 100 µs, a port of the switch has 32 kB, and a server answers after up to 20 µs. The sender is NewReno. One connection carries all answers of a server and keeps its window from block to block.

## Goodput

In Mb/s, over 200 blocks in margay and 50 in ns-2, as the range over three seeds. Of 1,000 Mb/s 973 are payload.

| Servers | RTO of 200 ms at least, ns-2.35 | margay | 1 ms, ns-2.35 | margay | 200 µs, margay |
| --- | --- | --- | --- | --- | --- |
| 1 | 956 | 962 | 956 | 962 | 962 |
| 2 | 200 to 491 | 67 to 68 | 945 to 954 | 911 to 938 | 908 |
| 4 | 397 to 956 | 41 to 42 | 952 to 953 | 931 to 941 | 919 to 921 |
| 8 | 64 to 70 | 30 to 31 | 948 to 954 | 918 to 921 | 909 to 912 |
| 16 | 35 to 37 | 17 | 893 to 915 | 909 to 914 | 857 to 867 |
| 32 | 22 | 10 | 704 to 742 | 855 to 870 | 784 to 796 |
| 64 | 9 | 6 | 450 to 489 | 710 to 722 | 736 to 745 |

One run of 64 servers takes margay 0.024 s with either RTO, and ns-2 2.4 s with 1 ms and 151 s with 200 ms. With 128 servers ns-2 had not ended after twelve minutes, and margay gives 2, 271 to 274, and 670 to 690 Mb/s.

The paper gives its results in the text. With 200 ms goodput falls by nearly an order of magnitude at 8 servers and by nearly two at 64 and 128. In margay it falls by 1.5 orders at 8 servers and by more than two at 64. With 1 ms the client's link is full for 8 to 16 servers, as here, and half used at 128, where margay has 27%.

## Two to four servers

With an RTO of 200 ms margay collapses from two servers on, and ns-2 not always. One RTO in a block costs 25 times the time of the block, so the goodput counts how many blocks have one. All links are alike and nothing in either simulator varies the time a packet takes, so at a full queue the arrivals of one flow can find a free place each time, and those of another never. That happens in nearly every block in margay, and in some of ns-2's. The paper adds "a random delay of up to 20 µs", and does not say whether to each answer, as here, or to each packet. With such a time for each packet, the last argument but one of the script, ns-2 gives 394 at two servers, 126 at four and 44 at eight.

## What this added

- `Config::persistent_connections`: a connection that carries one flow after another.
- A window grows only while at least half of it is used, as RFC 7661 has it. Before, a sender alone on the link left each block with a window of hundreds of packets, all of which it sent at once into the next.

## To run it again

```console
$ cargo run --release --features mimalloc --example vasudevan_2009
$ cargo run --release --features mimalloc --example vasudevan_2009 -- 16 200000 200 33000 1
$ ns reproductions/vasudevan-2009/ns-2.tcl 16 0.2 50 21 1
```
