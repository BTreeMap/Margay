# InfiniFlow

[InfiniFlow](https://doi.org/10.1145/3789240.3829135) (Tian, Liu, Xue, Shangguan, Yao, Mei, Huang, Xue and Xu, SIGCOMM 2026) gives a lossless link thousands of virtual channels. PFC and credit-based flow control (CBFC) set a part of the buffer aside for each lane. With InfiniFlow all channels of a port share the buffer. The port at the other end of the link hands out the credits, and it limits what a channel has in flight by the length of the queue that the channel has at the far end. We compare margay with the authors' ns-3 for all 3 kinds of flow control. With 1,024 hosts the mean FCT slowdown is within 2% for each of them. In the steady state of the authors' FPGA, the credits and limits of both simulators are within 3 packets of the measured ones.

## Setup

The reference is [the authors' repository](https://github.com/zerui-tian/infiniflow) at commit `25b9b32`. It has one ns-3 for each kind of flow control, the files of their flows, and what they measured on the FPGA. [ns-3.sh](ns-3.sh) runs it with [infiniflow.patch](infiniflow.patch), which lets the compiler set the number of lanes. margay is `examples/infiniflow_2026.rs` with the preset [`infiniflow-2026`](../../src/model/presets/infiniflow-2026.md). We had no access to the text of the paper, so all rules and scenarios are those of the repository.

Links have 100 Gb/s. Hosts use RoCEv2 without congestion control, so a flow has line rate until flow control stops it. ns-3 cuts every transmission time to whole ns, and a packet of 1,048 bytes takes 83 ns in place of 83.84. In this comparison margay's links take 79 ps per byte, which is 82.8 ns for a packet.

## A victim of an incast

Two switches share a link, and 40 MB of buffer in each are divided among 8 lanes. At time 0 the victim, a flow of 45 MB, starts from a host at the first switch to an idle host at the second. After 1 ms 4 hosts send 5 MB each to another host at the second switch, 1 of them from the first switch and in lane 3. This is Figure 2 of the paper. Ranges are over the 4 flows, and for the victim over 8 seeds.

| Flow control | Lane of the victim | FCT of the victim, ns-3 | margay | FCT of the incast, ns-3 | margay |
| --- | --- | --- | --- | --- | --- |
| CBFC | 3, with the incast | 5,027 µs | 4,993 µs | 1,683 to 1,685 µs | 1,672 to 1,674 µs |
| | 2, its own | 4,206 µs | 4,177 µs | 1,683 to 1,685 µs | 1,672 to 1,674 µs |
| PFC | 3, with the incast | 4,969 µs | 4,960 to 4,980 µs | 1,664 to 1,665 µs | 1,659 to 1,661 µs |
| | 2, its own | 4,156 µs | 4,146 µs | 1,664 to 1,665 µs | 1,659 to 1,661 µs |

With CBFC every packet brings a credit update for the other direction. In ns-3 the 2 take 84 ns, and in margay 83.4 ns. With this and the 83 and 82.8 ns of a packet alone the FCTs differ by less than 0.05%, but for the victim that shares the lane of the incast under PFC. It depends on which of 2 packets goes first when they come in at the same time, and margay draws that from the seed.

## Lanes and buffers

1,024 hosts are at 32 leaves, with 8 spines above them. The authors' file has 36,317 flows of 100 B to 10 MB that start within 1 ms, and a lane for each. They bring 1.4x of what the links between leaves and spines carry in that time. Slowdown is the FCT over the FCT alone in the network. The table has the mean over all flows in ns-3 and, after the slash, in margay, for the buffer of a switch, as in Figure 3 of the paper. A flow takes the same spine in both.

| Flow control | Lanes | 20 MB | 50 MB | 100 MB | 200 MB | 500 MB | 1 GB |
| --- | --- | --- | --- | --- | --- | --- | --- |
| CBFC | 8 | 2.74 / 2.69 | 3.75 / 3.71 | 5.10 / 5.10 | 7.07 / 7.07 | 9.73 / 9.75 | 11.17 / 11.17 |
| | 16 | 2.02 / 2.00 | 2.34 / 2.33 | 2.81 / 2.78 | 3.52 / 3.50 | 4.88 / 4.89 | 5.95 / 5.96 |
| | 32 | 1.88 / 1.85 | 1.89 / 1.87 | 2.03 / 2.01 | 2.27 / 2.26 | 2.83 / 2.82 | 3.42 / 3.42 |
| PFC | 8 | loses packets | 4.65 / 4.67 | 6.28 / 6.32 | 9.01 / 9.04 | 13.96 / 14.09 | 17.17 / 17.35 |
| | 16 | loses packets | 2.80 / 2.83 | 3.29 / 3.32 | 4.14 / 4.19 | 6.11 / 6.17 | 8.09 / 8.20 |
| | 32 | loses packets | loses packets | 2.30 / 2.32 | 2.58 / 2.59 | 3.23 / 3.26 | 4.08 / 4.11 |

The 99th percentile is within 4% in every case.

Without congestion control a larger buffer only holds more packets of long flows in front of those of short ones, and more lanes keep them apart. PFC needs room for the packets that still arrive after a pause, 14.7 kB for a lane here, and has a third of the part of a lane for them. Where that is less, ns-3 loses packets.

With small buffers and CBFC margay's mean is 1% to 2% lower. The cause is the order in which a host sends. In ns-3 a host takes turns between its flows, and in margay between its lanes and then between the flows of a lane. With margay's order (`NIC_LANES=1`) ns-3 has 1.85, 1.87 and 2.01 with 32 lanes and 20, 50 and 100 MB, as margay does.

## InfiniFlow

The same network has 1,024 channels per port, and the file gives each flow one. The flows start within 0.4 ms. In that time they bring 41% or 86% of what the links of the hosts carry, and 1.6x or 3.3x of what the links between leaves and spines carry. A switch has 6.4, 3.2 or 1.6 MB of buffer, which is 100, 50 or 25 kB per port. This is a part of Figure 15, which also has 4,096 channels: with these ns-3 needs more than the 8 GB of our machine. margay picks other spines for the flows than ns-3 here. Ranges are over 3 seeds.

| Load of the hosts' links | Buffer | Mean slowdown, ns-3 | margay | 99th percentile, ns-3 | margay |
| --- | --- | --- | --- | --- | --- |
| 41% | 6.4 MB | 1.48 | 1.47 to 1.48 | 5.6 | 5.4 to 5.6 |
| | 1.6 MB | 1.65 | 1.64 to 1.65 | 6.8 | 6.6 to 6.9 |
| 86% | 6.4 MB | 2.38 | 2.38 to 2.40 | 12.0 | 12.0 to 12.4 |
| | 3.2 MB | 2.42 | 2.43 to 2.46 | 12.1 | 12.1 to 12.6 |
| | 1.6 MB | 3.11 | 3.08 to 3.15 | 16.3 | 15.9 to 16.6 |

The authors' plot has a mean of 1.46 and 2.35 for ideal flow control. So 50 kB per port are enough for 1,024 channels at the higher load, where CBFC would have 49 bytes for each.

## The FPGA

The authors measured 2 flows that cross a link of 98.3 Gb/s and then one of 50 Gb/s, in packets of 1 kB. A port has room for 64 of them. The table has the mean from 50 to 350 µs, in packets, for the port in front of the first link, and the room that is left at the far end of it. This is Figure 21.

| | Credits | Limit of a channel | In flight in a channel | Room left |
| --- | --- | --- | --- | --- |
| FPGA | 41.7 | 10.0 | 10.5 | 54.4 |
| ns-3 | 44.0 | 11.0 | 10.0 | 57.0 |
| margay | 44.0 | 11.0 | 10.0 | 56.4 |

It begins alike too. The credits fall to 23 packets after 5.7 µs on the FPGA, and to 24 after 5.6 µs in both simulators. The limit of a channel falls to 6 on the FPGA, and to 9 in the simulators.

## Other differences

- A credit update is a frame of its own in ns-3, which waits for the packet on the wire. In margay it goes into that packet, as in Ultra Ethernet 1.1.
- With InfiniFlow a host of margay is behind a switch with 2 ports, which is its NIC. This adds 4 µs to an FCT, and the example subtracts them.

## How to run

```console
$ F=target/infiniflow/ns-3/simulator/ns-3-infiniband/examples/SharedCredit-FC/3-motivation/flows/W4_load160-sigma2_8.txt
$ reproductions/infiniflow-2026/ns-3.sh victim cbfc 1
$ cargo run --release --features mimalloc --example infiniflow_2026 -- victim fc=cbfc byte=79
$ reproductions/infiniflow-2026/ns-3.sh fabric cbfc $F 8 100000 >ns-3.txt
$ cargo run --release --features mimalloc --example infiniflow_2026 -- fabric flows=$F lanes=8 kb=100000 byte=79 paths=ns-3 >margay.txt
$ cargo run --release --features mimalloc --example infiniflow_2026 -- table margay.txt
$ reproductions/infiniflow-2026/ns-3.sh prototype 350 >ns-3.csv
$ cargo run --release --features mimalloc --example infiniflow_2026 -- prototype >margay.csv
```

The flow files for InfiniFlow are in `ns-3-infiniflow-mmf/examples/SharedCredit-FC/15-evaluation/flows`, and the FPGA's measurements in `ns-3/simulator/result/fpga-data`. The first run of the script fetches the simulator and compiles it in `target/`. It is a download of 120 MB, and a run of 1,024 hosts takes 5 to 10 minutes.
