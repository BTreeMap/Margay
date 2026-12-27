# Swift

[Swift](https://doi.org/10.1145/3387514.3406591) (Kumar et al., SIGCOMM 2020) keeps the delay of a flow at a target. The target grows with the length of the path and as the window shrinks, and a window below one packet becomes one packet in several RTTs. Broadcom's htsim has an implementation. On the same flows and paths margay's flow completion times are within 0.3% of htsim's in a permutation and within 1.6% in incasts, on average over flows, once two errors in htsim are corrected. margay takes a 17th to 40% of the time. The scenarios of the paper were run as well. margay shows the effect the paper reports for each part of Swift, but not the loss of throughput it reports for windows of at least one packet.

## Against htsim

htsim is [csg-htsim](https://github.com/Broadcom/csg-htsim) at commit `841d9e7` with [htsim.patch](htsim.patch), run by [htsim.sh](htsim.sh). margay is `examples/swift_2020.rs` with the preset `csg-htsim-841d9e7`. Both simulate a fat tree with links of 100 Gb/s and 1 µs, packets of 4,000 bytes and a base target of 20 µs. Flow n takes path n, and no queue is ever full, so there is nothing random in either.

Every flow has 2 MB and starts at once with a window of 15 packets. The table compares the completion time of each flow in the two simulators, and gives when the last flow ended. Ranges are over three sets of flows.

| Flows | Mean difference | Largest difference | Last flow in htsim, µs | Last flow in margay, µs |
| --- | --- | --- | --- | --- |
| Permutation, 1,024 hosts | 0.26% to 0.29% | 3.7% | 813.6 to 869.9 | 813.6 to 873.8 |
| Incast, 15 hosts to one | 0.12% to 0.71% | 1.8% | 2,409 to 2,412 | 2,410 to 2,412 |
| Incast, 127 hosts to one | 1.2% to 1.6% | 6.5% | 20,340 to 20,348 | 20,336 to 20,346 |

Two errors were found in htsim by this comparison, and the patch corrects them. A copy of a route lost its hop count and every flow sends on a copy, so topology scaling was off. In an incast of 15, flows from the receiver's own rack and pod then end after 757 to 1,412 µs and the other twelve after 2,366 to 2,410 µs. With the correction all fifteen end between 2,308 and 2,409 µs. The second error rounds the window down to whole packets in flow scaling. `AS_PUBLISHED=1` runs htsim with both.

## Windows below one packet

Here 40 flows of 80 kB from each of 127 hosts go to one receiver. They start within 100 µs with a window of one packet, and their fair share of the target delay is less than a tenth of a packet. The table gives completion times in milliseconds, as ranges over three sets of start times.

| Simulator | First decile | Median | Mean | 90th percentile | Last |
| --- | --- | --- | --- | --- | --- |
| htsim | 11.3 to 12.1 | 23.4 to 24.0 | 22.7 to 23.2 | 31.1 to 31.3 | 142.9 to 147.3 |
| htsim, `NEWEST_WINDOW=1` | 14.9 to 15.0 | 24.1 to 24.7 | 23.5 to 23.7 | 31.0 to 31.1 | 34.0 to 36.1 |
| margay | 14.1 to 14.6 | 24.2 to 24.6 | 23.4 to 23.6 | 31.0 to 31.3 | 33.8 to 36.6 |

The two simulators pace such a window differently, and the paper does not say which is right. htsim sets the time of the next packet as the last one leaves. An ACK that changes the window does not move it, and the packet leaves even if the last one is still in flight. In margay the ACK moves the packet, and one packet at most is in flight. With margay's two rules in htsim, its distribution is margay's within 6% at the first decile and 3% elsewhere.

## The experiments of the paper

`examples/swift_2020_incast.rs` runs the experiments of table 3 and figures 17, 21 and 22 at 50 Gb/s. The paper gives the base target, 25 µs, and the minimum window, 0.001 packets, and no other parameter of Swift. The others are htsim's, which its comments call guesses, so a number of the paper can be met only by chance and the comparison is of the effect of each part of Swift.

| Experiment | Paper | margay |
| --- | --- | --- |
| 5,000 flows to one host, windows down to 0.001 packets: mean RTT, packets lost | 110.2 µs, 0.0003% | 166.2 µs, none |
| The same with windows of at least one packet | 2,027.4 µs, 28.7% | 2,004.5 µs, 19.3% |
| Jain's index of these flows with flow scaling, and without | 0.91, 0.78 | 0.89, 0.77 |
| Throughput of a flow from the same rack and one from another with topology scaling, Gb/s | 24.88 and 24.66 | 24.19 and 25.81 |
| The same without it | 28.89 and 20.63 | 41.18 and 8.82 |
| Mean RTT of 100 flows with a base target of 15 to 70 µs and no scaling | follows the target | 1.18 to 1.36 times the target |

- Windows below one packet turn an RTT of 2 ms with loss into one below 0.2 ms without. The buffer of the port is not given. 2,027 µs at 50 Gb/s is 12.7 MB, so the port here has 12.5 MB, and the RTT of the second row is an input and not a result.
- The paper's throughput falls to 8.7 Gb/s in the second row. In margay the port always has a queue and stays at 50 Gb/s. We do not know what held the testbed back.
- The index depends on the time it is taken over, which the paper does not give. The table has 2 s. Over 1 s margay has 0.86 and 0.65, and over 3 s 0.91 and 0.83.
- Without topology scaling the difference between the two flows grows with that of their RTTs. The far path has two more switches each way, and with links of 1 µs its RTT is 4 µs longer. The paper does not give its RTTs.

## Time taken

The table shows wall time from start to exit on the machine of [performance.md](../../docs/performance.md), the best of three runs with one thread each. htsim is built by its Makefile and does not sample its receivers.

| Flows | htsim | margay | Ratio |
| --- | --- | --- | --- |
| Permutation, 1,024 of 2 MB | 4.54 s | 0.83 s | 5.5 |
| Incast, 127 of 2 MB | 0.18 s | 0.07 s | 2.6 |
| Incast, 5,080 of 80 kB | 3.31 s | 0.19 s | 17 |

## To run it again

```console
$ reproductions/swift-2020/htsim.sh incast.cm
$ cargo run --release --features mimalloc --example swift_2020 -- 8 incast.cm
$ cargo run --release --features mimalloc --example swift_2020_incast
```

The first run of the script fetches csg-htsim and builds it in `target/`. `gen_incast.py` and `gen_permutation.py` in its `sim/datacenter/connection_matrices` make the flows: `python3 gen_incast.py incast.cm 128 127 2000000 0 1` for 127 hosts to one, with seeds 1, 2 and 3. For the 5,080 flows each line of the matrix is `H->0 start S size 80000` with S from 0 to 99, and both programs take the first window as an argument: `htsim.sh many.cm 1` and `8 many.cm initial=1`.
