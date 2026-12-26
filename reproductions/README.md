# Reproductions

Each directory here takes a published result, runs its scenario on margay, and gives margay's numbers beside the published ones and beside a new run of the original simulator where it still builds. It has the name of the preset the values come from. [roadmap.md](../docs/roadmap.md) sets the bar at 30 to 50 papers.

The table gives each result, what margay gets, and what it was compared with.

| Result | margay | Compared with |
| --- | --- | --- |
| [Ultra Ethernet](ue-1.1/README.md) with NSCC: flow completion times | ranges over four seeds overlap in twelve cases, in a sixth to a quarter of the time | uet-htsim on the same flows |
| [REPS](ue-1.1/README.md#packet-spraying-around-slow-links) and three other ways to spray packets around slow links | median flow completion time within 0.3% for each on 1,024 hosts | uet-htsim on the same flows |
| Ultra Ethernet with receiver credit, RCCC, alone and with NSCC | median and last completion time within 1% in nine cases, except one median | uet-htsim on the same flows |
| [MRC](mrc-2026/README.md) with failed ports, switches and paths | the same share of throughput lost for each, and none for failures between switches | the measurements in the paper |
| [HPCC](hpcc-2019/README.md), DCQCN, TIMELY and DCTCP over RoCEv2: flow completion times of web search flows on 320 hosts | mean slowdown within 3% for each at 30% and 50% load, in a 16th to a 24th of the time | the ns-3 of the HPCC authors, on the same flows |
| [PowerTCP](powertcp-2022/README.md) and five others under an incast of 10 flows | peak queue within 3%, queue over time within 2% | the ns-3 of the PowerTCP authors |
| [Opera](opera-2020/README.md), racks joined by rotors: flow completion times of web search flows on 648 hosts | median within 1% and mean within 3% at 1%, 5% and 10% load, in 10% to 43% of the time | the simulator of the Opera authors, on the same flows and paths |
| [CONGA, LetFlow and DRILL](conga-2014/README.md) against ECMP in a leaf-spine fabric: flow completion times of web search flows under DCTCP | mean within 4% in twelve of fourteen cases and within 9% in two, in a 40th to a 47th of the time | the ns-3 of the Hermes authors, on the same flows |
| [NDP](ndp-2017/README.md) flow completion times | within 0.5%, in a seventh to a quarter of the wall-clock time | htsim on the same flows |
| [DCTCP](dctcp-2010/README.md) queue length at 2 to 40 flows | peak within 1 packet of the paper's analysis, within 3 of ns-3 | the analysis, and ns-3.49, which runs 45 to 56 times longer |
| DCTCP throughput over two bottlenecks | within 2.6% with a minimum cwnd of 2 segments | the testbed figures in the paper |
| TCP throughput against loss rate, [Mathis et al.](mathis-1997/README.md) | 1.3% to 2.3% below the paper's constants at a loss rate of 1 in 10,000 | the constants the paper derives |
| [CUBIC](rfc-9438/README.md)'s average window against loss rate | follows the window function of RFC 9438 from loss to loss within 2%; as Reno, within 4% of margay's Reno | the function and the tables of RFC 9438 |
| [BBR](bbr-2016/README.md), one flow over 10 Mb/s and 40 ms | mean queue of 4.0 packets and a goodput of 9.460 Mb/s | ns-3.49 with its rate sample corrected: 3.1 packets and 9.446 Mb/s. As released it keeps 27 packets |
| BBR's goodput against random loss of 1% to 10% | within 2% | what its gains give by arithmetic |
| Link utilization with small buffers, [Appenzeller et al.](appenzeller-2004/README.md) | within 0.6 points in all 16 rows of the paper's table | the paper's table and ns-2.35 |

## Next

The table lists results chosen for reproduction, with what each paper says about its own simulations. Each row was read from the paper or the page named.

| Paper | Simulator of its authors | Simulated network | Claim to reproduce |
| --- | --- | --- | --- |
| [Fine-grained TCP retransmissions](https://www.pdl.cmu.edu/ftp/Storage/sigcomm147-vasudevan.pdf), SIGCOMM 2009 | ns-2, and two clusters | One client and 4 to 128 servers on one switch at 1 Gb/s, 32 kB of buffer a port, a round trip of 100 µs; a block of 1 MB striped over the servers and asked for again when it has arrived, 200 times | With a least timeout of 200 ms goodput falls by nearly an order of magnitude at 8 servers. With 1 ms the client's link is full for 8 to 16 servers and half used at 128 |
| [pFabric](https://people.csail.mit.edu/alizadeh/papers/pfabric-sigcomm13.pdf), SIGCOMM 2013 | ns-2 | 144 hosts, 9 leaf and 4 spine switches, 10 Gb/s to hosts and 40 Gb/s between switches; flows from the web search and data mining size distributions, arriving as a Poisson process | Average completion time within 0.7% to 17.8% of an ideal scheduler for web search and 1.7% to 10.6% for data mining, at loads from 10% to 80% |
| [Homa](https://doi.org/10.1145/3230543.3230564), SIGCOMM 2018 | OMNeT++ | 144 hosts in 9 racks, 10 Gb/s and 40 Gb/s, 250 ns inside a switch; five workloads, among them the web search of the DCTCP paper | At 80% load the 99th percentile slowdown of the shorter half of flows is at most 2.2 |

Congestion control for TCP is reproduced in the order of the signal each algorithm reads, because a simulator is right for a study when the signal its controller reads is right. Loss is checked by the square root law and by buffer sizing, ECN marks by DCTCP, the time between losses by CUBIC, and the rate of delivery with the lowest RTT by BBR. Next is delay, with Vegas, whose backlog at equilibrium its paper states in packets, and then BBRv3, which [draft-ietf-ccwg-bbr](https://datatracker.ietf.org/doc/draft-ietf-ccwg-bbr/) specifies. Its published results are measurements, so its comparison is with a second implementation.

ns-2, which four of these papers used, runs here as Ubuntu packages it, so each of them can be compared with a new run of its own simulator. Incast needs little beyond the TCP sender that is written: a client that asks again when a block has arrived, which the inputs of a run cannot yet say. pFabric comes next among the others: Homa uses its network, compares against it, and shares its web search workload. Its network, the two size distributions and Poisson arrivals are written ([workloads.md](../docs/workloads.md)). It still needs a queue that serves and drops by a priority carried in the packet, its sender, completion times by flow size, and the ideal scheduler its results are measured against.
