# Swift

[Swift](https://doi.org/10.1145/3387514.3406591) (Kumar et al., SIGCOMM 2020) controls the delay of a flow to a target, which it scales with the number of hops and with the window. For large incasts the window can drop below 1 packet, so that a sender transmits one packet every few RTTs. We compare margay with the Swift in Broadcom's htsim on the same flows and paths. On average over flows, the flow completion time (FCT) differs by 0.3% in a permutation and by up to 1.6% in incasts, once 2 bugs in htsim are fixed. We also run the paper's experiments. Each mechanism of Swift has the effect that the paper reports, except that margay does not show the throughput loss it reports for windows of at least 1 packet.

## Comparison with htsim

Both simulate a fat tree with 100 Gb/s links, 1 µs per link, 4,000-byte packets and a base target delay of 20 µs. Flow n takes path n and no queue overflows, so neither run has any randomness. Every flow is 2 MB and starts at time 0 with a window of 15 packets. htsim is [csg-htsim](https://github.com/Broadcom/csg-htsim) at commit `841d9e7` with [csg-htsim.patch](../csg-htsim.patch), run by [htsim.sh](htsim.sh). margay is `examples/swift_2020.rs` with the preset [`csg-htsim-841d9e7`](../../src/model/presets/csg-htsim-841d9e7.md).

The table shows the FCT difference per flow and the max FCT. Ranges are over 3 sets of flows.

| Flows | Mean difference | Max difference | Max FCT, htsim | margay |
| --- | --- | --- | --- | --- |
| Permutation, 1,024 hosts | 0.27% to 0.29% | 4.3% | 813.6 to 869.9 µs | 813.6 to 872.0 µs |
| 15:1 incast | 0.26% to 0.73% | 2.7% | 2,409 to 2,412 µs | 2,409 to 2,410 µs |
| 127:1 incast | 1.3% to 2.3% | 7.1% | 20,340 to 20,348 µs | 20,332 to 20,341 µs |

The patch fixes 2 bugs that this comparison found in htsim. First, a copy of a route loses its hop count, and every flow sends on a copy, which disables topology scaling. In the 15:1 incast the 3 flows from the receiver's pod then finish after 757 to 1,412 µs and the other 12 after 2,366 to 2,410 µs. With the fix all 15 finish between 2,308 and 2,409 µs. Second, flow scaling rounds the window down to whole packets. `AS_PUBLISHED=1` runs htsim with both bugs.

## Windows below 1 packet

Each of 127 hosts sends 40 flows of 80 kB to one receiver. The 5,080 flows start within 100 µs with a window of 1 packet, and their fair share at the target delay is below 0.1 packets. The table shows the FCT in ms as ranges over 3 sets of start times.

| Simulator | 10th percentile | Median | Mean | 90th percentile | Max |
| --- | --- | --- | --- | --- | --- |
| htsim | 11.3 to 12.1 | 23.4 to 24.0 | 22.7 to 23.2 | 31.1 to 31.3 | 142.9 to 147.3 |
| htsim, `NEWEST_WINDOW=1` | 14.9 to 15.0 | 24.1 to 24.7 | 23.5 to 23.7 | 31.0 to 31.1 | 34.0 to 36.1 |
| margay | 14.0 to 14.8 | 23.8 to 24.8 | 23.1 to 23.7 | 30.7 to 31.2 | 32.8 to 35.8 |

The paper does not say how to pace such a window, and the simulators differ. htsim schedules the next packet when the last one leaves. A later ACK that changes the window does not move it, and it leaves even if the last packet is still in flight. margay reschedules the packet on every ACK and keeps at most 1 packet in flight. With margay's rules in htsim (`NEWEST_WINDOW=1`) the distributions agree within 6% at the 10th percentile and at the maximum, and within 4% elsewhere.

## The paper's experiments

`examples/swift_2020_incast.rs` runs Table 3 and Figures 17, 21 and 22 of the paper at 50 Gb/s. The paper gives the base target (25 µs) and the minimum window (0.001 packets) but no other parameter. We take the others from htsim, whose comments call them guesses. So the comparison is about the effect of each mechanism, not about absolute numbers.

| Experiment | Paper | margay |
| --- | --- | --- |
| 5,000:1 incast, windows down to 0.001 packets: mean RTT, loss rate | 110.2 µs, 0.0003% | 164.4 µs, 0 |
| The same with windows of at least 1 packet | 2,027.4 µs, 28.7% | 2,004.5 µs, 19.3% |
| Jain's index of these flows with flow scaling, and without | 0.91, 0.78 | 0.89, 0.77 |
| Topology scaling: throughput of an intra-rack and an inter-rack flow, Gb/s | 24.88 and 24.66 | 24.19 and 25.81 |
| Without topology scaling | 28.89 and 20.63 | 41.18 and 8.82 |
| Mean RTT of 100 flows with a base target of 15 to 70 µs, no scaling | follows the target | 1.18x to 1.37x the target |

- The paper does not give the buffer size. An RTT of 2,027 µs at 50 Gb/s is 12.7 MB of queue, so we use 12.5 MB. The RTT in the second row is therefore an input, not a result.
- In the second row the paper's throughput drops to 8.7 Gb/s, and margay keeps the link busy at 50 Gb/s. We do not know what limited the testbed.
- Jain's index depends on the interval it is computed over, which the paper does not give. We use 2 s. Over 1 s margay has 0.86 and 0.65, over 3 s 0.91 and 0.83.
- Without topology scaling the gap between the 2 flows grows with the difference of their RTTs. In margay the inter-rack RTT is 4 µs longer. The paper does not give its RTTs.

## How to run

```console
$ reproductions/swift-2020/htsim.sh incast.cm
$ cargo run --release --features mimalloc --example swift_2020 -- 8 incast.cm
$ cargo run --release --features mimalloc --example swift_2020_incast
```

The first run of the script fetches csg-htsim and builds it in `target/`. `gen_incast.py` and `gen_permutation.py` in its `sim/datacenter/connection_matrices` generate the flows: `python3 gen_incast.py incast.cm 128 127 2000000 0 1` is the 127:1 incast with seed 1. For the 5,080 flows each line of the matrix is `H->0 start S size 80000` with S from 0 to 99, and both programs take the initial window as an argument: `htsim.sh many.cm 1` and `8 many.cm initial=1`.
