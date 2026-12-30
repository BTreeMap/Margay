# TDTCP

In a hybrid network the packet network and the circuits take turns. [TDTCP](https://doi.org/10.1145/3544216.3544254) (Chen et al., SIGCOMM 2022) treats each of them as a time-division network (TDN) and keeps a congestion window, an RTT and a loss recovery per TDN. The ToR notifies its hosts of a TDN change, and a segment is only declared lost by ACKs for its own TDN. On the paper's testbed TDTCP has 24% more throughput than CUBIC and DCTCP, and as much as reTCP with dynamic buffer resizing. In margay it has 22% more than CUBIC, 24% more than DCTCP, and 5% less than that reTCP.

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
| Bandwidth and latency differ | 13.7 | 13.5 | 16.5 | 17.5 | 16.7 | 21.3 |
| Bandwidth differs | 18.2 | 19.0 | 20.2 | 21.2 | 20.3 | 21.3 |
| Latency differs, fast | 80.4 | 81.1 | 81.8 | 85.6 | 74.8 | 98.0 |
| Latency differs, slow | 9.8 | 9.8 | 9.6 | 9.8 | 9.8 | 9.8 |

The paper mostly has figures. margay agrees with these statements in its text:

- If only bandwidth differs, CUBIC and DCTCP are slightly below TDTCP, and reTCPdyn is close to the capacity. In margay they are 10% and 6% below, and reTCPdyn has 99.5% of the capacity.
- If only latency differs, TDTCP equals CUBIC. In margay it is 7% below.
- TDTCP keeps the shortest ToR queue. If both differ, the median latency between the ToRs is 54 µs in margay, against 147 µs with CUBIC, 129 with DCTCP and 104 with reTCPdyn.

## What the gain depends on

- Tail losses. A segment lost at the end of a circuit is followed by nothing in its own TDN until the next circuit, 1.2 ms later. The paper leaves such a tail to RACK. margay also declares a segment lost if one sent later over the other TDN has arrived and the longest RTT has passed. Without this rule the gain over CUBIC is 15%.
- Desynchronized senders. If every sender switches its window as soon as it is notified, and not with its next ACK, 16 hosts burst into a ToR queue of 16 packets, and TDTCP has 11.2 Gb/s, 18% less than CUBIC.

## Differences

- If only latency differs, DCTCP is below CUBIC in the paper. In margay they are equal.
- reTCP without resizing equals CUBIC in the paper and has 20% more in margay. [The page of reTCP](../retcp-2020/README.md#differences) has the same difference, and we do not know its cause.
- In the paper TDTCP has at most 7 retransmissions per circuit in 90% of weeks and 54 in the worst, and CUBIC 15 and 133. margay has 18 and 72 for TDTCP, and 11 and 29 for CUBIC. It counts the retransmissions of all flows during the circuit, and the paper does not say what it counts.
- The paper gives mean RTTs of 100 and 40 µs. We use the delays in the scripts of its testbed.
- Not run: MPTCP, which TDTCP outperforms by 41% in the paper.

## How to run

```console
$ cargo run --release --features mimalloc --example tdtcp_2022 -- tdtcp both
$ cargo run --release --features mimalloc --example tdtcp_2022 -- cubic both
```
