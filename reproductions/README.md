# Reproductions

Each directory here takes a published result, runs its scenario on margay, and gives margay's numbers beside the published ones and beside a new run of the original simulator where it still builds. It has the name of the preset the values come from. [roadmap.md](../docs/roadmap.md) sets the bar at 30 to 50 papers.

The table gives each result, what margay gets, and what it was compared with.

| Result | margay | Compared with |
| --- | --- | --- |
| [Ultra Ethernet](ue-1.1/README.md) with NSCC: flow completion times | ranges over four seeds overlap in twelve cases, in a sixth to a quarter of the time | uet-htsim on the same flows |
| [REPS](ue-1.1/README.md#packet-spraying-around-slow-links) and three other ways to spray packets around slow links | median flow completion time within 0.3% for each on 1,024 hosts | uet-htsim on the same flows |
| Ultra Ethernet with receiver credit, RCCC, alone and with NSCC | ranges over four seeds of the median and the last completion time overlap or are less than 1% apart, in nine cases | uet-htsim on the same flows |
| [MRC](mrc-2026/README.md) with failed ports, switches and paths | the same share of throughput lost for each, and none for failures between switches | the measurements in the paper |
| [RoCEv2 beside MRC](mrc-2026/README.md#beside-rocev2) on 16 hosts at 400 Gb/s: collisions under ECMP, and a victim of incast | flows at line rate, a half, a third and a quarter. The victim has 26 to 129 Gb/s with PFC alone and is 30% below line rate with DCQCN | the measurements in the paper: line rate, a half and a third, 30 to 100 Gb/s, and about 25% |
| [HPCC](hpcc-2019/README.md), DCQCN, TIMELY and DCTCP over RoCEv2: flow completion times of web search flows on 320 hosts | mean slowdown within 3% for each at 30% and 50% load, in a 16th to a 24th of the time | the ns-3 of the HPCC authors, on the same flows |
| PFC without congestion control, and what [DCQCN](dcqcn-2015/README.md) changes: shares of four flows, and a victim flow | the victim gets 9.3 Gb/s, and 4.7 Gb/s once two senders join elsewhere. The sender next to the receiver gets up to half the link | the testbed in the paper: 10 and 4.5 Gb/s, and up to 20 of 40 Gb/s |
| [PowerTCP](powertcp-2022/README.md) and five others under an incast of 10 flows | peak queue within 3%, queue over time within 2% | the ns-3 of the PowerTCP authors |
| [Opera](opera-2020/README.md), racks joined by rotors: flow completion times of web search flows on 648 hosts | median within 1% and mean within 3% at 1%, 5% and 10% load, in 10% to 43% of the time | the simulator of the Opera authors, on the same flows and paths |
| A TCP flow over a circuit that comes and goes, [c-Through](c-through-2010/README.md) | the speed of a new circuit after 1 ms, and that of the packet switches 0 to 426 ms after it has gone, by window and buffer | the testbed in the paper: 5 ms, and a few tens of milliseconds |
| TCP over a circuit of 180 us in every 4.8 ms, [reTCP](retcp-2020/README.md): the share of the circuit that CUBIC uses with 4 to 128 packets held for it, and with room made ahead for CUBIC and reTCP | with packets held at all times, 20% to 100%, within 6 points. With room and reTCP 1.86 times that of CUBIC with 16 packets, and the 99th percentile of the time in the network 1.14 times | the testbed in the paper: 21% to 100%, 1.91 and 1.20 |
| [TDTCP](tdtcp-2022/README.md), TCP with a window for each of two networks that take turns: throughput against CUBIC, DCTCP and reTCP | 26%, 25% and 2% more, and 1% less than CUBIC where the networks have the same bandwidth | the testbed in the paper: 24%, 24% and as much, and as much as CUBIC |
| [CONGA, LetFlow and DRILL](conga-2014/README.md) against ECMP in a leaf-spine fabric: flow completion times of web search flows under DCTCP | mean within 4% in twelve of fourteen cases and within 9% in two, in a 40th to a 47th of the time | the ns-3 of the Hermes authors, on the same flows |
| [pFabric](pfabric-2013/README.md): flow completion times on 144 hosts | mean within 0.2%, in a third to a half of the time | the simulator of the pHost authors, on the same flows |
| pFabric against an ideal scheduler, 10% to 80% load of web search and data mining flows | mean 0.7% to 11.1% above it | the paper: 0.7% to 17.8% |
| [Swift](swift-2020/README.md): flow completion times of a permutation of 1,024 hosts, and of incasts | within 0.3% by flow, on average, and within 1.6%, in a 17th to 40% of the time | htsim on the same flows and paths, with two errors corrected |
| What Swift's scaling of the target delay and its windows below one packet do for 5,000 flows to one host | an RTT of 166 us and no loss, and 2 ms and loss without such windows. Jain's index of 0.89 with flow scaling and 0.77 without | the testbed in the paper: 110 us and 2 ms, 0.91 and 0.78 |
| [NDP](ndp-2017/README.md) flow completion times | within 0.5%, in a seventh to a quarter of the wall-clock time | htsim on the same flows |
| [Homa](homa-2018/README.md): completion times of the messages of five workloads at 80% load on 144 hosts | mean within 0.5% for three and 1.2% for two, in a 75th to a 94th of the time | the simulator of the Homa authors, on the same messages |
| Homa's queues, the slowdown of its short messages, and the load a receiver takes with one grant at a time and with seven | 13 of 15 mean queue lengths the same to 0.1 KiB and two within 0.4 KiB, a 99th percentile of 1.89 to 2.23, and 62.5% and 88.7% | the paper: at most 2.2, and about 63% and 89% |
| [DCTCP](dctcp-2010/README.md) queue length at 2 to 40 flows | peak within 1 packet of the paper's analysis, within 3 of ns-3 | the analysis, and ns-3.49, which takes 50 to 57 times as long |
| DCTCP throughput over two bottlenecks | within 2.6% with a minimum cwnd of 2 segments | the testbed figures in the paper |
| TCP throughput against loss rate, [Mathis et al.](mathis-1997/README.md) | 1.3% to 2.3% below the paper's constants at a loss rate of 1 in 10,000 | the constants the paper derives |
| [CUBIC](rfc-9438/README.md)'s average window against loss rate | follows the window function of RFC 9438 from loss to loss within 2%; as Reno, within 4% of margay's Reno | the function and the tables of RFC 9438 |
| [BBR](bbr-2016/README.md), one flow over 10 Mb/s and 40 ms | mean queue of 4.0 packets and a goodput of 9.460 Mb/s | ns-3.49 with its rate sample corrected: 3.1 packets and 9.446 Mb/s. As released it keeps 27 packets |
| BBR's goodput against random loss of 1% to 10% | within 2% | what its gains give by arithmetic |
| [BBR version 3](draft-ietf-ccwg-bbr-07/README.md): the queue of 1, 2 and 32 flows, in RTTs | peaks of 0.90 for one flow, a median of 1.13 to 1.18 for two and 3.26 to 3.42 for 32 | a testbed with Linux (Bless et al.): peaks near 0.95, above 1.0, and 3.67 |
| BBR version 3 beside CUBIC with buffers of 0.25 to 16 BDPs | Jain's index within 0.08 at six sizes and 0.12 at one | a testbed with Linux (Zeynali et al.) |
| [Vegas](low-2000/README.md), five flows with RTTs of 15 to 40 ms on one link | 9.8 packets queued, and rates of 1,180 to 1,266 KB/s | the model of Low et al.: 10 packets and 1,200 KB/s. Their runs of ns-2: 9.8 packets and 1,161 to 1,247 KB/s |
| [Buffers of 2 to 200 packets](enachescu-2006/README.md) for 40 windows of 32 packets, Enachescu et al. | throughput within 0.02 | ns-2.35 on the same scenario |
| [Incast](vasudevan-2009/README.md): goodput of a block read from 1 to 64 servers, Vasudevan et al. | collapses with an RTO of 200 ms from 2 servers on, by 1.5 orders at 8. With 1 ms the link is full to 16 servers | ns-2.35: the same collapse from 8 servers on, and a full link to 16 servers |
| Link utilization with small buffers, [Appenzeller et al.](appenzeller-2004/README.md) | within 0.8 points in all 16 rows of the paper's table | the paper's table and ns-2.35 |

## Next

The table lists results chosen for reproduction, with what each paper says about its own simulations. Each row was read from the paper or the page named.

| Paper | Simulator of its authors | Simulated network | Claim to reproduce |
| --- | --- | --- | --- |
| [ABM](https://doi.org/10.1145/3544216.3544252), SIGCOMM 2022 | ns-3 | 256 hosts, 8 leaves and 8 spines at 10 Gb/s, 4 to 1 oversubscribed, buffers of 9.6 KB per port and Gb/s | With CUBIC, the 99th percentile slowdown of incast flows is 12.6%, 90% and 94% lower than the best of four other ways to share a buffer at 20%, 40% and 80% load |
| [MPTCP](https://doi.org/10.1145/2018436.2018467), SIGCOMM 2011 | htsim | a fat tree of 128 hosts at 100 Mb/s | In a permutation TCP with ECMP gets less than half of the capacity. With 8 subflows most flows get 90% of a link, and none less than half |

Congestion control for TCP is reproduced in the order of the signal each algorithm reads, because a simulator is right for a study when the signal its controller reads is right. Loss is checked by the square root law and by buffer sizing, ECN marks by DCTCP, the time between losses by CUBIC, delay by Vegas, and the rate of delivery with the lowest RTT by BBR and its version 3.
