# Reverie

[Reverie](https://www.usenix.org/conference/nsdi24/presentation/addanki-reverie) (Addanki, Bai, Schmid and Apostolaki, NSDI 2024) shares the buffer of a switch between RDMA and TCP. SONiC, the usual switch software, gives lossless and lossy traffic pools and thresholds of their own, so a burst of one takes the buffer of the other. Reverie admits both by a single threshold on the free buffer, and holds against it not the length of a queue but its moving average, so that a queue may exceed the threshold for the length of a burst. On the same flows margay and the authors' ns-3 agree. Under bursts of RDMA Reverie has 45% to 55% fewer PFC pauses than SONiC in margay and 44% to 53% fewer in ns-3. Under bursts of TCP the lower FCT that the paper reports comes from a rule of the authors' program that its text does not have. Without that rule Reverie is slower than SONiC, by 9% to 13% in ns-3 and by 3% to 10% in margay.

## Setup

There are 16 leaves with 16 hosts each and 4 spines, with 25 Gb/s and 2 µs on every link. A switch has 2.56 MB. RoCEv2 with DCQCN uses a class with PFC, and CUBIC with a minimum RTO of 1 ms another class without. The two classes take turns packet by packet at every port.

We run 2 cases of the paper for 50 ms each:

- TCP carries web search flows, and hosts query 16 others that answer at the same time with 2 MB in total over RDMA.
- RDMA carries the web search flows, and the answers have 1.5 MB in total and use TCP.

margay is `examples/reverie_2024.rs` with the preset [`reverie-2024`](../../src/model/presets/reverie-2024.md). It writes its flows to a file, which gives each of them its spine as well. [ns-3.sh](ns-3.sh) runs the same file on the authors' [ns3-datacenter](https://github.com/inet-tub/ns3-datacenter) at commit `4dd55d8` with the settings of their script. An FCT slowdown is the FCT over 1 base RTT (17.28 µs) plus the transmission time of the flow at 25 Gb/s.

The paper holds every packet against the same threshold. In the authors' program the first 100 packets of a TCP flow have a threshold 1,024 times as high under Reverie, a rule that ABM has for the first RTT of a flow. Under SONiC they do not. The tables have Reverie by the paper and by the program.

## Bursts of RDMA

The load is that of the TCP flows on the uplinks. "Answers" is the mean FCT slowdown of the RDMA answers, and "short flows" the 99th percentile of TCP flows up to 100 kB.

| Load | Buffer | Pauses, ns-3 | margay | Answers, ns-3 | margay | Short flows, ns-3 | margay |
| --- | --- | --- | --- | --- | --- | --- | --- |
| 20% | SONiC | 5,004 | 5,153 | 12.1 | 12.2 | 11.8 | 12.4 |
| | Reverie | 2,790 | 2,813 | 11.9 | 11.9 | 7.8 | 8.5 |
| | Reverie, program | 2,848 | 2,824 | 11.9 | 11.9 | 7.3 | 8.0 |
| 40% | SONiC | 6,388 | 6,338 | 13.5 | 13.3 | 16.5 | 17.2 |
| | Reverie | 3,369 | 3,348 | 12.8 | 12.8 | 10.9 | 11.6 |
| | Reverie, program | 3,229 | 3,295 | 12.8 | 12.8 | 9.9 | 9.3 |
| 60% | SONiC | 8,579 | 8,830 | 15.1 | 15.0 | 16.9 | 22.1 |
| | Reverie | 3,995 | 3,967 | 13.2 | 13.3 | 40.4 | 37.7 |
| | Reverie, program | 4,139 | 4,001 | 13.2 | 13.2 | 11.0 | 10.1 |

The paper reports 60% fewer pauses than SONiC and an FCT of the answers that is 18.5% lower, both on average over the loads. At 60% load we have 52% to 55% and 11% to 13%. Without the rule of the program more than 1% of the short TCP flows wait for an RTO at that load.

## Bursts of TCP

The load is that of the RDMA flows. "Answers" is the mean FCT slowdown of the TCP answers, and "short flows" the 99th percentile of RDMA flows up to 100 kB.

| Load | Buffer | Answers, ns-3 | margay | Short flows, ns-3 | margay |
| --- | --- | --- | --- | --- | --- |
| 20% | SONiC | 17.4 | 18.6 | 9.0 | 10.4 |
| | Reverie | 18.9 | 19.1 | 10.3 | 9.6 |
| | Reverie, program | 11.3 | 11.7 | 9.8 | 10.3 |
| 40% | SONiC | 17.4 | 17.5 | 13.2 | 13.6 |
| | Reverie | 18.9 | 18.3 | 13.8 | 13.7 |
| | Reverie, program | 11.7 | 11.4 | 13.5 | 12.8 |
| 60% | SONiC | 17.9 | 18.0 | 22.8 | 20.3 |
| | Reverie | 20.2 | 19.7 | 21.6 | 20.6 |
| | Reverie, program | 13.1 | 12.1 | 23.5 | 20.5 |

All 94 packets of an answer are among the first 100 of its flow, so the program admits them as long as the pool has room. That gives the answers a slowdown 27% to 35% lower than under SONiC in ns-3 and 33% to 37% lower in margay, and the paper reports 33.7%. By the rule of the paper it is higher than under SONiC, by 9% to 13% in ns-3 and by 3% to 10% in margay.

The median over flows of the FCT in margay over that in ns-3 is between 0.99 and 1.01 in every row of both tables.

## Differences

- The slowest answers over TCP take longer in ns-3. Under SONiC at 20% load 89 of the 4,128 need more than 2 ms there and 28 in margay. That is not traced.
- Under bursts of TCP at 40% load, the switches with SONiC's buffer send 1,216 pauses in margay and 692 in ns-3. That is not traced.
- The paper has 2 queries a second from each host. We have 20, so that 50 ms have 258 to 267 of them.
- The program sets headroom aside for a class of control packets as well, whose bytes it does not count. The preset does the same with a class that has no traffic.
- Not run: ABM, which the authors extend to lossless classes, PowerTCP for RDMA, which the paper has under bursts of TCP, and other sizes of bursts.

## How to run

```console
$ cargo run --release --features mimalloc --example reverie_2024 -- tcp=40 write=flows.txt
$ cargo run --release --features mimalloc --example reverie_2024 -- flows=flows.txt sharing=sonic
$ reproductions/reverie-2024/ns-3.sh flows.txt sonic
$ cargo run --release --features mimalloc --example reverie_2024 -- rdma=40 tcp=0 rdma-burst=0 tcp-burst=1500000
```

`sharing` is `reverie`, `reverie-ns3` for the rule of the program, or `sonic`, in the example and in the script. The first run of the script fetches ns3-datacenter and builds it in `target/`.
