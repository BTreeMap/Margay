# TCP with a window for each of two networks

Racks with a packet network and circuits have two networks that take turns. [Chen et al.](https://doi.org/10.1145/3544216.3544254) (SIGCOMM 2022) give a TCP connection a congestion window, an RTT and a loss recovery for each, which they call a time-division network (TDN). The switch of a rack tells its hosts which of the two is there, and a segment is judged by what its own TDN delivers. On their testbed this sender, TDTCP, has 24% more throughput than CUBIC and DCTCP, and as much as reTCP with room made ahead of a circuit. margay has 25%, and 2% more than that reTCP.

## What was run

margay is `examples/tdtcp_2022.rs` with the preset [`tdtcp-2022`](../../src/model/presets/tdtcp-2022.md). The testbed is that of [reTCP](../retcp-2020/README.md), with other numbers. 16 hosts of a rack send without end to 16 of another, for 3,000 weeks of 1.4 ms. In the last 180 us of a week there is a circuit, and in the 20 us before it nothing leaves. The switch of the rack holds 16 packets of 9,000 bytes for the other rack. The paper runs four pairs of networks:

| | Circuit | Each of the two links of the packet network |
| --- | --- | --- |
| Both differ | 100 Gb/s, 10 us | 10 Gb/s, 20 us |
| Bandwidth differs | 100 Gb/s, 10 us | 10 Gb/s, 5 us |
| Delay differs, fast | 100 Gb/s, 10 us | 100 Gb/s, 20 us |
| Delay differs, slow | 10 Gb/s, 10 us | 10 Gb/s, 20 us |

TDTCP is part of margay's TCP: `Config::tdns` says how many networks there are, and a switch's program sends its hosts a `Tdn` when another one comes. As in the authors' kernel, a sender goes over to the window of that network with its next ACK.

## Results

The table shows the goodput of all flows in Gb/s. reTCPdyn is reTCP with room for 50 packets from 150 us before a circuit. The last column is what the two networks can carry.

| | CUBIC | DCTCP | reTCP | reTCPdyn | TDTCP | At most |
| --- | --- | --- | --- | --- | --- | --- |
| Both differ | 13.7 | 13.7 | 15.9 | 16.8 | 17.2 | 21.3 |
| Bandwidth differs | 18.1 | 19.1 | 20.3 | 21.2 | 20.3 | 21.3 |
| Delay differs, fast | 82.6 | 73.4 | 79.0 | 83.1 | 81.8 | 98.0 |
| Delay differs, slow | 9.8 | 9.8 | 9.8 | 9.8 | 9.8 | 9.8 |

The paper has figures and few numbers. margay agrees with these of its statements:

- Where both differ, TDTCP has 24% more than CUBIC and DCTCP and as much as reTCPdyn. In margay it has 26% and 25% more, and 2% more than reTCPdyn.
- Where bandwidth differs, CUBIC and DCTCP are slightly below TDTCP, and reTCPdyn is close to the most there is. In margay CUBIC and DCTCP are 11% and 6% below, and reTCPdyn has 99.5% of the most.
- Where delay differs, TDTCP and CUBIC are the same and DCTCP is below them. In margay TDTCP is 1% below CUBIC, and DCTCP 11%.
- TDTCP keeps the shortest queue at the switch of the rack. Where both differ, the median time from switch to switch is 55 us in margay. It is 150 us with CUBIC, 137 with DCTCP and 114 with reTCPdyn.

## What this found

- What is lost at the end of a circuit has no later segment of its own network after it until the next circuit, 1.2 ms on. At first margay waited for that one, and TDTCP had 21% more than CUBIC. The paper leaves such a tail to RACK. In margay a segment is now also lost if one that left later has arrived over the other network and the longest RTT has passed.
- The gain needs senders that go over one after another. If each does so as soon as it is told, and not with its next ACK, TDTCP has 12.2 Gb/s, 11% less than CUBIC: 16 hosts then send the window of a circuit at one moment to a switch with room for 16 packets.

## What differs

- reTCP without more room has as much as CUBIC in the paper, and 16% more in margay. The page of [reTCP](../retcp-2020/README.md#what-differs) has the same difference, and its cause is not known.
- In the paper a circuit makes TDTCP send at most 7 segments again in nine weeks of ten and 54 in the worst, and CUBIC 15 and 133. margay counts what is sent again while the circuit is there, by all flows: 14 and 103 for TDTCP, 10 and 43 for CUBIC. The paper does not say what it counts. TDTCP sends more again than CUBIC in margay, and less in the paper.
- The paper gives mean RTTs of 100 us and 40 us. The delays above are those in the scripts of its testbed.
- The paper also has MPTCP, which margay does not. TDTCP has 41% more than MPTCP there.

## To run it again

```console
$ cargo run --release --features mimalloc --example tdtcp_2022 -- tdtcp both
$ cargo run --release --features mimalloc --example tdtcp_2022 -- cubic both
```
