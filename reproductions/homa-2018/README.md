# Homa

[Homa](https://doi.org/10.1145/3230543.3230564) (Montazeri et al., SIGCOMM 2018) sends the first bytes of a message at once, and the rest as the receiver grants them. A receiver grants to the few messages with the fewest bytes left and gives each a priority of its own, so that short messages pass long ones in the queues of the switches. On the same messages the mean completion time in margay is within 0.5% of that in the simulator of Homa's authors for three of their five workloads, and within 1.2% for the other two. margay takes a 75th to a 94th of the time. It also has the queue lengths of the paper's Table 1, 13 of the 15 means to the last digit, and the loads that Homa carries with one grant at a time and with seven.

## What was run

margay is `examples/homa_2018.rs` with the transport `src/model/homa.rs` and the preset `homa-2018`. The network is the paper's: 144 hosts at 10 Gb/s in 9 racks, 4 aggregation switches at 40 Gb/s, 250 ns in a switch, and 1.5 µs of software on the way from host to host. A port has eight classes with strict priority and no limit to its queues, and racks spray packets over the four switches. Messages have the sizes of the paper's workloads W1 to W5 and start as a Poisson process at every host, each for another host drawn at random. Load is what data, headers and grants take of the hosts' links.

The reference is [HomaSimulation](https://github.com/PlatformLab/HomaSimulation) at commit `ab09ecb` on OMNeT++ 4.6. [homasim.sh](homasim.sh) builds it and runs it on a list of messages that margay writes, and [homasim.patch](homasim.patch) makes it print each message. Slowdown is the time a message takes over its time alone, as HomaSimulation works that out.

HomaSimulation gives a packet that needs no grant its class by the bytes left of its message, and so the last RTTbytes of a granted message. In the paper the size of the message decides. This page has the rule of HomaSimulation, `left=1` in the example. With the paper's rule the mean queue lengths below stay the same, and the 99th percentile of the slowdown of the shorter half of messages changes by at most 0.03 for W1 to W4.

## Against the authors' simulator

Both simulators ran the same messages at 80% load for the time in the table. It compares the mean completion time, and then the mean and the 99th percentile of the slowdown for each tenth of the messages by size. Left out is the start, in which the routers of HomaSimulation ask for the addresses of hosts.

| Workload | Time | Messages | Mean completion time | Mean slowdown of the tenths | 99th percentile of the tenths | CPU time, HomaSimulation and margay |
| --- | --- | --- | --- | --- | --- | --- |
| W1, key-value store | 1 ms | 407,052 | -0.2% | -0.4% to 0.1% | -0.8% to 0.6% | 46 s, 0.6 s |
| W2, web search RPCs | 2 ms | 467,926 | 0.0% | -0.3% to 0.2% | -0.6% to 0.5% | 52 s, 0.7 s |
| W3, all RPCs of a datacenter | 5 ms | 207,973 | 0.5% | -0.2% to 0.3% | -0.7% to 0.8% | 53 s, 0.6 s |
| W4, Hadoop | 20 ms | 19,071 | 1.0% | -1.1% to 1.0% | -1.2% to 3.9% | 179 s, 1.9 s |
| W5, web search flows | 50 ms | 2,403 | 1.1% | -2.4% to 1.7% | two or three messages each | 351 s, 4.1 s |

A scheduled packet of HomaSimulation has 14 bytes less of a header than the others and as many more of payload. margay has one header for all, so long messages take 1% longer.

## Against the paper

Table 1 of the paper gives the queue lengths at 80% load in KiB, as arriving packets find them, with what is left of the packet on the wire.

| Queue | | W1 | W2 | W3 | W4 | W5 |
| --- | --- | --- | --- | --- | --- | --- |
| Rack to spine, mean | paper | 0.7 | 1.0 | 1.6 | 1.7 | 1.7 |
| | margay | 0.7 | 1.0 | 1.6 | 1.7 | 1.7 |
| Spine to rack, mean | paper | 0.8 | 1.1 | 1.8 | 1.7 | 1.6 |
| | margay | 0.8 | 1.1 | 1.8 | 1.7 | 1.6 |
| Rack to host, mean | paper | 1.7 | 5.5 | 12.8 | 17.3 | 17.3 |
| | margay | 1.7 | 5.5 | 12.8 | 17.7 | 17.4 |
| Rack to spine, longest | paper | 21.1 | 30.0 | 50.3 | 82.7 | 93.6 |
| | margay | 13.2 | 22.2 | 42.4 | 51.3 | 62.9 |
| Spine to rack, longest | paper | 22.4 | 34.1 | 57.1 | 92.2 | 78.1 |
| | margay | 18.5 | 25.2 | 53.7 | 68.8 | 51.0 |
| Rack to host, longest | paper | 58.7 | 93.0 | 117.9 | 146.1 | 126.4 |
| | margay | 33.3 | 75.1 | 105.0 | 136.2 | 116.6 |

The longest queue grows with the length of a run. The authors' configuration sends messages for 1.2 to 3.75 s. margay sent them for 20 ms, 60 ms, 500 ms, 1 s and 1.9 s.

The next table has what the paper says of Homa in its text. The slowdown is at 80% load, the 99th percentile in the worst of the five tenths with the shortest messages. The two loads are those that the hosts' links carry under W4 when more is offered than they can.

| | Paper | margay |
| --- | --- | --- |
| Slowdown of the shorter half of messages, 99th percentile | at most 2.2 | 1.96, 2.01, 2.23, 2.11 and 1.89 for W1 to W5 |
| Load that a receiver takes with one grant at a time | about 63% | 62.5% |
| The same with seven | 89% | 88.7% |

A receiver that grants to one message at a time waits whenever the sender of that message serves another first. `tests/homa.rs` has the case that the paper draws for this, and checks it to the picosecond.

## Differences

- A receiver of Homa measures its traffic to divide the classes. Here the sizes that divide them are worked out from the workload before a run, as in HomaSimulation.
- Messages go one way. Nobody asks for a message of which every packet was lost, which in Homa the client of an RPC does. Nothing is lost here.
- For two hosts in one rack HomaSimulation leaves the 250 ns of the switch out of the time of a message alone. A message of a few bytes then has a slowdown of 1.15 at least. The example leaves them out too.
- The comparison with pFabric, pHost, NDP and PIAS, and the implementation in RAMCloud, were not run.

## To run it again

```console
$ git clone https://github.com/PlatformLab/HomaSimulation
$ SIZES=HomaSimulation/RpcTransportDesign/OMNeT++Simulation/homatransport/sizeDistributions
$ cargo run --release --features mimalloc --example homa_2018 -- $SIZES workload=3 left=1 ms=500 warm=50
$ cargo run --release --features mimalloc --example homa_2018 -- $SIZES workload=4 left=1 ms=300 warm=100 load=1000 scheduled=1
$ cargo run --release --features mimalloc --example homa_2018 -- $SIZES workload=3 left=1 ms=5 write=messages.txt each=1 >margay.txt
$ reproductions/homa-2018/homasim.sh messages.txt 4 '512 2637 7294' >homasim.txt
```

Both print a line for each message: sender, start in nanoseconds, bytes, and the nanoseconds it took. The first run of the script fetches OMNeT++ and HomaSimulation and builds them in `target/`.
