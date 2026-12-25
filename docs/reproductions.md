# Reproductions

Each section takes results that were obtained on another simulator and gives margay's beside them. [roadmap.md](roadmap.md) sets the bar at 30 to 50 papers. One is here.

## NDP

[NDP](https://doi.org/10.1145/3098822.3098825) (Handley et al., SIGCOMM 2017) cuts a packet to its header when a queue is full, sends every packet of a flow on a different path, and lets the receiver pace the sender with pulls. Its authors evaluated it in htsim. On the same flows margay and htsim agree to 0.5% on the median, the 99th percentile and the last completion time, and to 3% on the number of packets sent again. margay takes a seventh to a quarter of the time.

### What was run

htsim is [csg-htsim](https://github.com/Broadcom/csg-htsim) at commit `841d9e7`, built with its Makefile, run as `htsim_ndp -strat perm`. margay is `examples/ndp.rs`, which reads htsim's connection matrices and prints the same lines. The model is `src/model/ndp.rs`, written from htsim's `ndp.cpp`.

Both simulate a fat tree of 432 hosts with 9,000-byte packets, 64-byte headers and 1 µs per link. The flows come from htsim's generators: a permutation, in which every host sends to one other host, and incasts, in which many hosts send to host 0 at the same instant. Two settings are used. The first is htsim's defaults: 100 Gb/s, queues of 15 packets, a first window of 15 packets. The second is the paper's: 10 Gb/s and queues of 8 packets, with a first window of 30 packets.

htsim ran with seeds 13, 1 and 2 and margay with seeds 1, 2 and 3 in the first setting, and with two seeds each in the second. A range in a table is the range over seeds.

### htsim's defaults

The table shows when flows were acknowledged in full, in microseconds from their start, and how many packets were sent a second time.

| Flows | Simulator | First | Median | 99th percentile | Last | Sent again |
| --- | --- | --- | --- | --- | --- | --- |
| Permutation, 432 of 2 MB | htsim | 167.2 to 167.5 | 304.1 to 304.4 | 308.0 to 308.7 | 309.3 to 310.1 | 0 |
| | margay | 167.2 | 304.5 to 304.7 | 308.4 to 309.4 | 309.0 to 310.2 | 0 |
| Incast, 100 of 135 kB | htsim | 272.6 to 410.4 | 1,070.3 | 1,106.2 | 1,106.2 | 1,476 |
| | margay | 231.3 to 240.0 | 1,070.3 to 1,071.8 | 1,107.7 to 1,109.9 | 1,107.7 to 1,109.9 | 1,478 |
| Incast, 431 of 135 kB | htsim | 2,531.8 to 3,057.7 | 4,611.1 to 4,611.7 | 4,766.2 | 4,769.2 | 6,477 |
| | margay | 2,542.1 to 2,854.9 | 4,610.2 to 4,611.0 | 4,765.5 to 4,767.4 | 4,770.3 to 4,770.4 | 6,479 |
| Incast, 431 of 900 kB | htsim | 29,348.8 to 29,904.1 | 31,444.0 to 31,444.8 | 31,599.2 to 31,599.3 | 31,602.1 to 31,602.3 | 6,477 |
| | margay | 29,375.2 to 29,688.0 | 31,443.3 to 31,444.0 | 31,598.5 to 31,600.5 | 31,603.4 to 31,603.5 | 6,479 |

The last flow of an incast ends 1.1 to 3.7 µs later in margay than in htsim. A packet takes 725 ns on a link, and margay sends two packets more a second time, so we think the two extra packets are most of that. The first flow of the 100-sender incast ends earlier in margay than in any of the three htsim runs. Which flow is first depends on which packets of the first window survive, and three seeds do not say whether the two simulators differ there.

### The paper's setting

The paper reports two numbers for this network (its section 6.1). In a permutation NDP uses 92% of the network and its slowest flow gets 9 Gb/s of 10. An incast of 450 kB responses completes 1% later than the best possible.

The table shows the same quantities from both simulators: 432 flows of 20 MB in a permutation, and 100 senders of 450 kB in an incast, whose best possible time is 36,256 µs on one 10 Gb/s link.

| Quantity | Paper | htsim | margay |
| --- | --- | --- | --- |
| Permutation: mean throughput, Gb/s | 9.2 | 9.17 | 9.18 to 9.19 |
| Permutation: slowest flow, Gb/s | 9 | 8.94 | 8.90 to 8.93 |
| Permutation: packets sent again | not given | 58,848 to 59,054 | 57,441 to 57,623 |
| Incast: last flow over the best possible | 1% | 1.37% to 1.39% | 1.41% |
| Incast: packets sent again | not given | 3,008 to 3,009 | 3,010 |

The paper's section 6.2 gives a first window of 30 packets for most of its simulations. We found no flow size for its permutation, so the 20 MB is our choice.

### Differences

Three differences remain, and their causes are not all known.

- margay sends 2% to 3% fewer packets again in the permutation at 10 Gb/s, and its slowest flow is up to 0.04 Gb/s slower. We have not traced this. Two places where the models differ are candidates: htsim gives negative acknowledgements a lower priority than acknowledgements where margay gives both the same, and htsim serves headers before data by a weighted round robin of 100,000 to 1 where margay always serves them first.
- The random numbers differ, and so does the order of events that fall in the same picosecond. Per-flow times therefore differ, and only statistics over flows are compared.
- With 431 senders in the paper's setting no flow completes in either simulator. The first windows overflow the queue of headers, and a packet whose header is lost is never sent again. The paper recovers such packets by returning headers to the sender, which margay does not model, and htsim's retransmission timer is switched off in this version.

One difference was found by this comparison and removed. A port in margay did not count the frame on the wire against the limit of its queue, and htsim does. With queues of 8 packets margay then trimmed a third fewer packets than htsim. A port now counts that frame until its last bit has left.

### Time taken

The table shows wall time for the whole program, start to exit, on the machine of [performance.md](performance.md): the best of three runs, or one run for the last row. htsim is built by its Makefile with `-O2`, margay with `cargo build --release`.

| Flows | htsim | margay | Ratio |
| --- | --- | --- | --- |
| Permutation, 432 of 2 MB | 1,316 ms | 345 ms | 3.8 |
| Incast, 431 of 135 kB | 230 ms | 34 ms | 6.8 |
| Incast, 431 of 900 kB | 603 ms | 107 ms | 5.6 |
| Permutation, 432 of 20 MB | 14,194 ms | 3,112 ms | 4.6 |

Both use one thread: margay runs on its sequential executor here. The last row is 20.8 million events in margay, 150 ns each.

### To run it again

```console
$ git clone https://github.com/Broadcom/csg-htsim && cd csg-htsim/sim
$ make
$ cd datacenter
$ python3 connection_matrices/gen_permutation.py perm.cm 432 432 2000000 0 1
$ python3 connection_matrices/gen_incast.py incast.cm 432 431 135000 0 1
$ ./htsim_ndp -nodes 432 -tm perm.cm -strat perm -end 200000 -seed 13
$ ./htsim_ndp -nodes 432 -tm perm.cm -strat perm -end 5000000 -linkspeed 10000 -q 8 -cwnd 30
```

```console
$ cargo run --release --example ndp -- 12 perm.cm seed=1
$ cargo run --release --example ndp -- 12 perm.cm seed=1 gbps=10 queue=8 window=30
```

Both print one line per flow with the time its last acknowledgement arrived, in microseconds. With `threads=2` margay runs in parts on two threads and prints the same lines.
