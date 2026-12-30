# DCQCN and PFC

[Zhu et al.](https://doi.org/10.1145/2785956.2787484) (SIGCOMM 2015) show on a 40 Gb/s testbed what PFC does to RoCEv2 flows without congestion control. A sender next to the receiver gets more than the others (unfairness), and a flow slows down although no link on its path is congested (victim flow). DCQCN, their congestion control, fixes both. margay reproduces both problems and what DCQCN does about them.

## Setup

margay is `examples/dcqcn_2015.rs` with the preset [`dcqcn-2015`](../../src/model/presets/dcqcn-2015.md): 4 racks of 5 hosts under 4 leaf and 2 spine switches, 40 Gb/s links, and 12 MB of shared buffer per switch. Marking thresholds, timers and PFC thresholds are those of the paper (Figure 14 and Section 4). Flows always have data to send. We run each scenario 40 times with different ECMP hashes, for 100 ms, and measure the throughput of each flow over the last 50 ms. Throughput is payload, of which a link carries 37.0 Gb/s.

## Unfairness

One host in each rack, H1 to H4, sends to a receiver in the rack of H4. The table shows the minimum, median and maximum throughput over the 40 runs in Gb/s.

| Sender | PFC alone | With DCQCN |
| --- | --- | --- |
| H1 | 4.6, 6.2, 12.3 | 8.4, 9.2, 10.3 |
| H2 | 4.6, 6.2, 12.3 | 8.0, 9.3, 10.6 |
| H3 | 6.2, 6.2, 12.3 | 8.2, 9.2, 10.3 |
| H4 | 12.3, 12.3, 18.5 | 7.9, 9.3, 10.7 |

The last switch pauses its ingress ports for equal shares of time. H4 has a port to itself, while H1 to H3 share the 2 uplinks. In the paper H4 also gets the most, up to 20 Gb/s when ECMP puts all others on one uplink, which is the case with 18.5 Gb/s here. The paper's minimum for H4 is above the maximum of the others. In margay H4 only ties with a sender that has an uplink to itself. With DCQCN the paper shows equal shares with little variance, as here.

## Victim flow

In the first rack, 4 hosts send to a receiver in rack 4, and a fifth, the victim, sends to rack 2. Then hosts of rack 3 join the incast. Their paths share no link with the victim's. The table shows the median throughput of the victim in Gb/s.

| Senders in rack 3 | PFC alone, paper | margay | With DCQCN, margay |
| --- | --- | --- | --- |
| 0 | 10 | 9.3 | 20.5 |
| 1 | only in a figure | 6.2 | 23.0 |
| 2 | 4.5 | 4.7 | 25.4 |

Pauses spread from the last switch through the spines to the uplinks of rack 1, where the victim's packets wait behind those of the incast. With DCQCN the victim does not lose throughput when senders join, as in the paper's Figure 9. In margay it gains, because the 4 flows that share its uplinks then send less.

## How to run

```console
$ cargo run --release --features mimalloc --example dcqcn_2015 -- 40
```
