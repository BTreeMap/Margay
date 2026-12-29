# TDTCP

In a hybrid network the packet network and the circuits take turns. [TDTCP](https://doi.org/10.1145/3544216.3544254) (Chen et al., SIGCOMM 2022) treats each of them as a time-division network (TDN) and keeps a congestion window, an RTT and a loss recovery per TDN. The ToR notifies its hosts of a TDN change, and a segment is only declared lost by ACKs for its own TDN. On the paper's testbed TDTCP has 24% more throughput than CUBIC and DCTCP, and as much as reTCP with dynamic buffer resizing. In margay it has 28% more than CUBIC, 29% more than DCTCP, and 3% more than that reTCP.

## Setup

The testbed is that of [reTCP](../retcp-2020/README.md) with other parameters: 16 hosts of a rack send to 16 of another without pause for 3,000 weeks of 1.4 ms. A week ends with 20 µs without light and a circuit of 180 µs. The ToR queue holds 16 packets of 9,000 bytes. The paper runs 4 combinations:

| Scenario | Circuit | Packet network, per link of 2 |
| --- | --- | --- |
| Bandwidth and latency differ | 100 Gb/s, 10 µs | 10 Gb/s, 20 µs |
| Bandwidth differs | 100 Gb/s, 10 µs | 10 Gb/s, 5 µs |
| Latency differs, fast | 100 Gb/s, 10 µs | 100 Gb/s, 20 µs |
| Latency differs, slow | 10 Gb/s, 10 µs | 10 Gb/s, 20 µs |

margay is `examples/tdtcp_2022.rs` with the preset [`tdtcp-2022`](../../src/model/presets/tdtcp-2022.md). TDTCP is part of margay's TCP: `Config::tdns` sets the number of TDNs, and the switch program sends `Tdn` messages to its hosts. As in the authors' kernel, a sender switches to the window of the new TDN with its next ACK.

## Results

The table shows the total goodput in Gb/s. reTCPdyn is reTCP with a queue that is resized to 50 packets 150 µs before a circuit. The last column is the capacity.

| Scenario | CUBIC | DCTCP | reTCP | reTCPdyn | TDTCP | Capacity |
| --- | --- | --- | --- | --- | --- | --- |
| Bandwidth and latency differ | 13.6 | 13.5 | 16.3 | 16.9 | 17.5 | 21.3 |
| Bandwidth differs | 17.8 | 18.9 | 20.2 | 21.2 | 20.5 | 21.3 |
| Latency differs, fast | 82.3 | 82.3 | 83.6 | 86.4 | 78.2 | 98.0 |
| Latency differs, slow | 9.8 | 9.8 | 9.8 | 9.8 | 9.8 | 9.8 |

The paper mostly has figures. margay agrees with these statements in its text:

- If only bandwidth differs, CUBIC and DCTCP are slightly below TDTCP, and reTCPdyn is close to the capacity. In margay they are 13% and 8% below, and reTCPdyn has 99.6% of the capacity.
- If only latency differs, TDTCP equals CUBIC. In margay it is 5% below.
- TDTCP keeps the shortest ToR queue. If both differ, the median latency between the ToRs is 54 µs in margay, against 145 µs with CUBIC, 138 with DCTCP and 108 with reTCPdyn.

## What the gain depends on

- Tail losses. A segment lost at the end of a circuit is followed by nothing in its own TDN until the next circuit, 1.2 ms later. The paper leaves such a tail to RACK. margay also declares a segment lost if one sent later over the other TDN has arrived and the longest RTT has passed. Without this rule the gain over CUBIC is 21%.
- Desynchronized senders. If every sender switches its window as soon as it is notified, and not with its next ACK, 16 hosts burst into a ToR queue of 16 packets, and TDTCP has 11.4 Gb/s, 16% less than CUBIC.

## Differences

- If only latency differs, DCTCP is below CUBIC in the paper. In margay they are equal.
- reTCP without resizing equals CUBIC in the paper and has 20% more in margay. [The page of reTCP](../retcp-2020/README.md#differences) has the same difference, and we do not know its cause.
- In the paper TDTCP has at most 7 retransmissions per circuit in 90% of weeks and 54 in the worst, and CUBIC 15 and 133. margay has 14 and 90 for TDTCP, and 10 and 24 for CUBIC. It counts the retransmissions of all flows during the circuit, and the paper does not say what it counts.
- The paper gives mean RTTs of 100 and 40 µs. We use the delays in the scripts of its testbed.
- Not run: MPTCP, which TDTCP outperforms by 41% in the paper.

## How to run

```console
$ cargo run --release --features mimalloc --example tdtcp_2022 -- tdtcp both
$ cargo run --release --features mimalloc --example tdtcp_2022 -- cubic both
```
