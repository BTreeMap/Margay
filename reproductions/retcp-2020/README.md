# TCP over circuits that last four round trips

[Mukerjee et al.](https://www.usenix.org/conference/nsdi20/presentation/mukerjee) (NSDI 2020) give two racks a circuit of 80 Gb/s for 180 us in every 4.8 ms, and a packet network of 10 Gb/s for the rest of the time. TCP's window does not grow to eight times the rate in four round trips, so CUBIC uses half of the circuit. The paper has two remedies. The switch of a rack makes room for more packets some time before the circuit comes, and a sender doubles its window when the switch says so in its ACKs, which is reTCP. With both, a testbed uses 1.91 times as much of the circuit, and the 99th percentile of the time in the network grows 1.20 times. margay has 1.86 and 1.14.

## What was run

margay is `examples/retcp_2020.rs` with the preset [`retcp-2020`](../../src/model/presets/retcp-2020.md). 16 hosts of a rack send without end to 16 of another for 3,000 weeks of 4.8 ms, as in the paper. The switch of the rack holds 16 packets of 9,000 bytes for the other rack. With room made ahead it holds 50, from some time before the circuit until the circuit goes. In the 20 us before a circuit nothing leaves. ACKs come back over the packet network while the circuit is there and over a circuit at other times, as on the testbed, so the RTT without queues is 40 us at all times.

The switch and the sender of the paper are written in `examples/etalon`, against the interfaces `Program` and `CongestionControl`. The switch sets ECE in the ACKs on their way to the senders while it has room for 50 packets.

## Results

The first table shows how much of the circuit CUBIC uses by the number of packets that the switch holds at all times. The arithmetic takes a window that does not grow at all during a circuit: what the switch holds and what the packet network has in flight in an RTT, 5.6 packets, over what the circuit has in flight, 44.4.

| Packets held | 4 | 8 | 16 | 32 | 64 | 128 |
| --- | --- | --- | --- | --- | --- | --- |
| Paper | 21% | 31% | 49% | 77% | 100% | 100% |
| margay | 20% | 30% | 47% | 82% | 100% | 100% |
| Arithmetic | 22% | 31% | 49% | 85% | 100% | 100% |

The 99th percentile of the time from switch to switch is 139 us with 16 packets and 485 us with 64. The paper has 123 and 484.

The second table shows CUBIC when the switch makes room for 50 packets some time before the circuit.

| us before the circuit | 0 | 300 | 600 | 900 | 1,200 | 1,500 | 1,800 | 2,100 | 2,400 | 2,700 | 3,000 |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| Paper | 49% | 60% | 65% | 72% | 79% | 86% | 91% | 96% | 98% | 97% | 97% |
| margay | 47% | 64% | 76% | 82% | 89% | 94% | 99% | 97% | 96% | 97% | 98% |

margay's CUBIC fills the room faster, by 11 points at most, at 600 us. At 1,800 us the 99th percentile is 362 us, and 286 us in the paper. The median stays between 132 and 139 us.

The third table shows reTCP with the same room.

| us before the circuit | 0 | 50 | 100 | 150 | 200 | 250 | 300 |
| --- | --- | --- | --- | --- | --- | --- | --- |
| Paper | 80% | 87% | 91% | 93% | 94% | 93% | 93% |
| margay | 74% | 85% | 88% | 88% | 90% | 89% | 89% |

At 150 us the 99th percentile is 159 us, and 147 us in the paper.

The last table shows other algorithms with room made 1,200 us ahead.

| | Reno | CUBIC | DCTCP | Vegas | BBR version 1 |
| --- | --- | --- | --- | --- | --- |
| Paper | 95% | 79% | 88% | 92% | 43% |
| margay | 93% | 89% | 73% | 64% | 40% |

BBR uses the least of the circuit in both, because it sets its window by the rate it has measured and not by the room it finds.

## What differs

- reTCP without more room gains little in the paper: 6 points with 32 packets and 2.65% on average over all sizes. In margay it goes from 47% to 73% with 16 packets and from 82% to 94% with 32. The burst of a doubled window finds more room in margay's switch than in the testbed's, and why is not known. ACKs that leave the receivers' rack in batches do not explain it: with one batch every 20 us reTCP still gains 20 points.
- Vegas and DCTCP leave more of the circuit unused in margay, by 28 and 15 points. The causes are not known.
- The speed of the hosts' links decides much. The paper gives 10 Gb/s, and the authors' code sets 40 Gb/s, which margay uses. At 10 Gb/s a host cannot send faster than the packet network, so packets wait at the host and not at the switch. CUBIC with 16 packets then has 38% in margay, and reTCP with room 150 us ahead has 69%.
- The testbed slows the network down 20 times and lets the kernel keep its own time, as far as the paper and the code show. margay therefore takes an RTO of at least 10 ms where Linux has 200 ms. With 200 ms, CUBIC has 44% with 16 packets, and reTCP has 85%.

## To run it again

```console
$ cargo run --release --features mimalloc --example retcp_2020 -- retcp 16 50 150
$ cargo run --release --features mimalloc --example retcp_2020 -- cubic 16 16 0
```
