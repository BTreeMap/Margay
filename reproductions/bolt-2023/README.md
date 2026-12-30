# Bolt

[Bolt](https://www.usenix.org/conference/nsdi23/presentation/arslan) (Arslan, Li, Kumar and Dukkipati, NSDI 2023) shortens the feedback loop of congestion control below an RTT. A switch with a queue notifies the sender itself (sub-RTT control, SRC). It lets other flows grow into the bandwidth of a flow that is about to end (proactive ramp-up, PRU), and into bandwidth that the link has left (supply matching, SM). In margay Bolt halves the queue of HPCC in a 5,000:1 incast, as in the paper, and fills a link that another flow leaves in half the time HPCC needs. PRU gains less than in the paper.

The authors' simulator is not public, so we compare with the paper. margay is `examples/bolt_2023.rs` with the preset [`bolt-2023`](../../src/model/presets/bolt-2023.md), which lists what the paper leaves open. HPCC has the parameters of [its own page](../hpcc-2019/README.md).

## Incast

50 hosts start 100 flows each to 1 receiver at the same time. All links have 100 Gb/s, and the base RTT is 5 µs. The table shows 99th percentiles, and the paper's numbers are from its Table 2.

| Algorithm | Queueing delay, paper | margay | FCT slowdown, paper | margay |
| --- | --- | --- | --- | --- |
| Bolt | 13.7 ms | 12.0 ms | 5,000 | 4,704 |
| HPCC | 23.1 ms | 24.4 ms | 5,037 | 4,704 |
| Swift | 23.5 ms | 16.9 ms | 7,017 | 4,866 |

The paper gives neither the flow size nor the packet size. We use the 500 kB of its other scenario and packets of 1,500 bytes. The slowdown is the FCT over the time in which the data of one flow alone crosses the network. The last ACK of such a flow comes 5% later. With 4,096 bytes the delay under Bolt is 13.7 ms. For Swift the paper gives parameters of its testbed only, and we use those.

## A flow joins, ends or is rerouted

2 flows cross a dumbbell with a base RTT of 8 µs. The second one joins at 100 µs, ends near 200 µs, or is on another path from 200 µs on. How their packets interleave on the shared link changes the result, so we shift this moment by up to an RTT in 100 runs and give the median and the range of 80% of them. We count from the moment the last packet of the second flow leaves the shared link. Its last ACK reaches the sender 7 µs later.

| Event | Algorithm | Measure | Paper | margay |
| --- | --- | --- | --- | --- |
| Join | Bolt | time until the queue is empty again | under 16 µs | 17 µs (17 to 18) |
| End | Bolt | time until the link is 95% busy | 1 µs | 8 µs (6 to 13) |
| End | HPCC | the same | 20 µs | 16 µs (14 to 16) |
| Reroute | Bolt | the same | 23 µs | 16 µs (14 to 18) |
| Reroute | Bolt without SM | the same | over 264 µs | 221 µs (214 to 229) |

Within 400 µs of the end of a flow the link is idle for 3 µs under Bolt and for 25 µs under HPCC. As a flow joins the queue reaches 63 kB under Bolt and 101 kB, a BDP, under HPCC. From there it takes 11 µs to drain under Bolt and 17 µs under HPCC.

- The paper says that Bolt drains the queue in under 2 RTTs, faster than a scheme that sees the queue after 1 RTT and then stops for another. We therefore count from the moment the second flow starts, and in margay Bolt takes 1 µs longer than that. It depends on how far the hosts are from the shared link, which the paper does not say: with 0.5 µs in place of our 1 µs (`host_ns=500`) it takes 13 µs.
- The paper does not say whether senders pace. margay's pace their window over the base RTT. Without pacing packets arrive in trains, a switch has a token for the first of a train only, and after the end of a flow the link takes 78 µs (45 to 104) to fill.
- PRU works through every switch on the path. Where the flow that ends leaves by another port of the second switch, the tokens there come from SM. With SM off PRU has no effect in this scenario.

## Utilization as flows end

5 hosts send 500 kB each to 1 receiver, about 15 µs apart. The table shows how busy the receiver's link is from the end of the first flow to the end of the last. The paper's Table 1 has 1 run. We take the mean and the range of 100 runs in which each flow starts up to an RTT later.

| PRU | SM | Paper | margay |
| --- | --- | --- | --- |
| off | off | 90.5% | 88.2% (77.0% to 94.6%) |
| on | off | 97.4% | 91.2% (85.6% to 95.7%) |
| off | on | 92.4% | 91.1% (85.1% to 95.3%) |
| on | on | 98.5% | 92.0% (86.6% to 95.8%) |

Each mechanism helps and both together help most, but they gain 4 points where the paper gains 8. By the paper's algorithm a packet leaves a token for PRU only if it finds less than 1 packet queued. Every flow adds a packet to its window each RTT, which keeps 3 packets queued on average with 5 flows, and more than half of the packets that end the flows of a run leave no token.

## How to run

```console
$ cargo run --release --features mimalloc --example bolt_2023 -- incast cc=hpcc
$ cargo run --release --features mimalloc --example bolt_2023 -- leave cc=bolt
$ cargo run --release --features mimalloc --example bolt_2023 -- reroute sm=0
$ cargo run --release --features mimalloc --example bolt_2023 -- completions
```

`join` is the third event. `cc` is `bolt`, `hpcc` or `swift`, `packet=4096` changes the packet size, and `pru=0` and `sm=0` turn PRU and SM off.
