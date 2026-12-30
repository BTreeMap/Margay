# Homa

[Homa](https://doi.org/10.1145/3230543.3230564) (Montazeri et al., SIGCOMM 2018) sends the first RTTbytes of a message without waiting, and the rest when the receiver grants it. A receiver grants to the few messages with the fewest bytes left and assigns each a priority, so short messages overtake long ones in switch queues. We run the paper's 5 workloads in margay and in the simulator of Homa's authors on the same messages. The mean completion time agrees within 0.5% for 3 workloads and 1.2% for the other 2. margay also reproduces the queue lengths of the paper's Table 1 and the load that Homa sustains with 1 and with 7 grants at a time.

## Setup

The network is the paper's: 144 hosts at 10 Gb/s in 9 racks, 4 aggregation switches with 40 Gb/s links, 250 ns per switch, and 1.5 µs of software delay. Ports have 8 strict priorities and unlimited queues, and ToR switches spray packets over the 4 uplinks. Message sizes follow W1 to W5 of the paper. Every host sends messages to random hosts as a Poisson process. Load includes data, headers and grants.

The reference is [HomaSimulation](https://github.com/PlatformLab/HomaSimulation) at commit `ab09ecb` on OMNeT++ 4.6. [homasim.sh](homasim.sh) builds it and runs it on a list of messages that margay writes. margay is `examples/homa_2018.rs` with the preset [`homa-2018`](../../src/model/presets/homa-2018.md).

HomaSimulation picks the priority of an unscheduled packet by the bytes left in its message, and the paper by the size of the message. This page uses HomaSimulation's rule on both sides (`left=1`). With the paper's rule the mean queue lengths below do not change, and the 99th percentile slowdown of the shorter half of messages changes by at most 0.03 for W1 to W4.

## Comparison with HomaSimulation

Both simulators run the same messages at 80% load. We leave out the start, in which the routers of HomaSimulation resolve addresses. Slowdown is the completion time of a message over its completion time alone in the network. We split the messages of each workload into 10 groups of equal count by size. The table shows how far margay is from HomaSimulation, over all messages and as the range over the 10 groups.

| Workload | Simulated time | Messages | Mean completion time | Mean slowdown, by size | 99th percentile, by size |
| --- | --- | --- | --- | --- | --- |
| W1, key-value store | 1 ms | 407,052 | -0.2% | -0.3% to 0.0% | -1.0% to 0.7% |
| W2, web search RPCs | 2 ms | 467,926 | 0.0% | -0.3% to 0.2% | -0.7% to 0.5% |
| W3, all RPCs of a datacenter | 5 ms | 207,973 | 0.5% | -0.3% to 0.2% | -1.0% to 1.0% |
| W4, Hadoop | 20 ms | 19,071 | 1.0% | -0.6% to 0.9% | -1.1% to 3.2% |
| W5, web search flows | 50 ms | 2,402 | 1.2% | -2.2% to 1.6% | too few messages |

Long messages take 1% longer in margay. A scheduled packet of HomaSimulation has 14 bytes less header and 14 bytes more payload than an unscheduled one, and margay has one header size for all.

## Comparison with the paper

Table 1 of the paper gives queue lengths at 80% load in KiB, as seen by arriving packets.

| Queue | | W1 | W2 | W3 | W4 | W5 |
| --- | --- | --- | --- | --- | --- | --- |
| ToR to aggregation, mean | paper | 0.7 | 1.0 | 1.6 | 1.7 | 1.7 |
| | margay | 0.7 | 1.0 | 1.6 | 1.7 | 1.7 |
| Aggregation to ToR, mean | paper | 0.8 | 1.1 | 1.8 | 1.7 | 1.6 |
| | margay | 0.8 | 1.1 | 1.8 | 1.7 | 1.6 |
| ToR to host, mean | paper | 1.7 | 5.5 | 12.8 | 17.3 | 17.3 |
| | margay | 1.7 | 5.5 | 12.8 | 17.7 | 17.5 |
| ToR to aggregation, max | paper | 21.1 | 30.0 | 50.3 | 82.7 | 93.6 |
| | margay | 16.5 | 22.1 | 49.2 | 59.4 | 58.1 |
| Aggregation to ToR, max | paper | 22.4 | 34.1 | 57.1 | 92.2 | 78.1 |
| | margay | 18.7 | 28.6 | 47.0 | 57.2 | 50.6 |
| ToR to host, max | paper | 58.7 | 93.0 | 117.9 | 146.1 | 126.4 |
| | margay | 33.8 | 74.8 | 105.6 | 134.3 | 116.8 |

Of the 15 means, 13 are identical. The max grows with the length of a run, and the authors' configuration simulates 1.2 to 3.75 s where we simulate 20 ms (W1) to 1.9 s (W5).

The next table compares statements in the paper's text. The slowdown is the 99th percentile at 80% load in the worst of the 5 groups of shortest messages. The sustained load is measured with W4 when the offered load is higher than the network can carry.

| | Paper | margay |
| --- | --- | --- |
| 99th percentile slowdown, shorter half of messages | at most 2.2 | 1.96, 2.01, 2.23, 2.11 and 1.88 for W1 to W5 |
| Sustained load with 1 grant at a time | about 63% | 62.3% |
| With 7 | 89% | 88.8% |

A receiver that grants to one message at a time idles whenever the sender of that message serves another first. `tests/homa.rs` checks the example that the paper draws for this to the picosecond.

## Differences

- A Homa receiver measures its traffic to choose the unscheduled priorities. Here, as in HomaSimulation, the cutoffs are computed from the workload before the run.
- Messages are one-way. If every packet of a message is lost, nobody asks for it again, which the client of an RPC does in Homa. Nothing is lost in these runs.
- For 2 hosts in one rack HomaSimulation omits the 250 ns of the switch from the completion time alone in the network, so a message of a few bytes has a slowdown of at least 1.15. margay's example does the same.
- Not run: pFabric, pHost, NDP and PIAS, which the paper compares with, and the implementation in RAMCloud.

## How to run

```console
$ git clone https://github.com/PlatformLab/HomaSimulation
$ SIZES=HomaSimulation/RpcTransportDesign/OMNeT++Simulation/homatransport/sizeDistributions
$ cargo run --release --features mimalloc --example homa_2018 -- $SIZES workload=3 left=1 ms=500 warm=50
$ cargo run --release --features mimalloc --example homa_2018 -- $SIZES workload=4 left=1 ms=300 warm=100 load=1000 scheduled=1
$ cargo run --release --features mimalloc --example homa_2018 -- $SIZES workload=3 left=1 ms=5 warm=0 write=messages.txt each=1 >margay.txt
$ reproductions/homa-2018/homasim.sh messages.txt 4 '512 2637 7294' >homasim.txt
```

Both print one line per message: sender, start in ns, bytes, and completion time in ns. The first run of the script fetches OMNeT++ and HomaSimulation and builds them in `target/`.
