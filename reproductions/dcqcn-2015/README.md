# DCQCN and PFC

[Zhu et al.](https://doi.org/10.1145/2785956.2787484) (SIGCOMM 2015) show on a testbed of 40 Gb/s what PFC does to RoCEv2 flows without congestion control: a sender next to the receiver gets more than the others, and a flow slows down although nothing on its own path is full. DCQCN, their congestion control, ends both. All four results hold in margay.

## What was run

margay is `examples/dcqcn_2015.rs` with the preset `dcqcn-2015`: four racks of five hosts, four leaf switches and two spines, 40 Gb/s everywhere, and 12 MB of shared buffer in each switch. The marking thresholds, the timers and the thresholds for a pause are those of the paper's Figure 14 and Section 4. Flows always have data. The paper sends 4 MB a thousand times for the first result and 250 MB 250 times for the second. margay runs each scenario 40 times, with other paths from ECMP each time, for 100 ms, and takes the throughput of each flow over the last 50 ms. The tables count payload, of which a link carries 37.0 Gb/s.

## Unfairness

One host in each rack, H1 to H4, sends to one receiver in the rack of H4. The table gives the least, the median and the highest throughput over the 40 runs, in Gb/s.

| Sender | PFC alone | With DCQCN |
| --- | --- | --- |
| H1 | 4.6, 6.2, 12.3 | 8.4, 9.4, 10.3 |
| H2 | 4.6, 6.2, 12.3 | 8.1, 9.3, 10.4 |
| H3 | 6.2, 6.2, 12.3 | 8.2, 9.3, 9.9 |
| H4 | 12.3, 12.3, 18.5 | 8.0, 9.2, 10.7 |

The last switch pauses each of its ports for the same share of time. H4 has a port to itself, and H1 to H3 share the two uplinks. In the paper the least throughput of H4 is above the highest of the others, and H4 gets up to 20 Gb/s, which is when ECMP sends all others over one uplink. In margay H4 never gets less than another, equals one that has an uplink to itself, and has half the link in the same case. With DCQCN the paper shows equal shares with little variance.

## A victim flow

Four hosts of the first rack send to one receiver in the fourth. A fifth host of the first rack, the victim, sends to the second rack. Then hosts of the third rack join the four, and no path of theirs has a link in common with the victim's. The table gives the median throughput of the victim, in Gb/s.

| Senders in the third rack | PFC alone, paper | margay | With DCQCN, margay |
| --- | --- | --- | --- |
| 0 | 10 | 9.3 | 20.5 |
| 1 | shown in a figure alone | 6.2 | 23.4 |
| 2 | 4.5 | 4.7 | 24.9 |

The pauses go from the last switch back through the spines to the uplinks of the first rack, where the victim's packets wait behind those of the others. With DCQCN the victim gets no less when senders join, as in the paper, whose Figure 9 gives no numbers in the text. It gets more in margay, because the four that share its uplinks then send less.

## To run it again

One thread takes 160 s for all of it.

```console
$ cargo run --release --features mimalloc --example dcqcn_2015 -- 40
```
