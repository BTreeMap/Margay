# NegotiaToR

[NegotiaToR](https://doi.org/10.1145/3651890.3672222) (Liang et al., SIGCOMM 2024) connects ToRs by a passive optical fabric, over which they also agree on who sends to whom. An epoch of 3.66 µs begins with a short slot for each pair of ToRs, for requests, grants and a packet of data. For the rest of the epoch an uplink sends to the ToR that it is matched with. The packet of data (piggybacking) and 3 priority queues let flows below 10 kB finish in 1.6 epochs on average at full load. We run the paper's 128 ToRs in margay. The 99th percentile flow completion time (FCT) of these flows is within 6% of the paper's at loads of 10% to 75%. At 100% it is 9% to 11% below, and depends on the sizes of long flows, which the paper does not give. The goodput is within 1.2 points.

## Setup

A ToR has servers with 400 Gb/s and 8 uplinks of 100 Gb/s, and is 2 µs from every other. An uplink has a laser that tunes to another wavelength in 10 ns, and arrayed waveguide grating routers (AWGRs) lead each wavelength to another ToR. In the parallel fabric 8 AWGRs have 128 ports each, so every uplink reaches every ToR. In the thin-clos fabric 64 AWGRs have 16 ports each, and an uplink reaches 16 ToRs. Flows have the sizes of a Hadoop cluster at Meta and arrive as a Poisson process for 30 ms between ToRs that are drawn evenly. The FCT is counted from ToR to ToR.

A match takes 3 epochs. In the first a ToR sends requests. In the second a ToR that was asked grants each of its uplinks to one of those that asked, by round-robin. In the third the first ToR accepts one grant for each of its own uplinks, also by round-robin, and sends.

margay is `examples/negotiator_2024.rs` with the transport `Negotiator` and the preset [`negotiator-2024`](../../src/model/presets/negotiator-2024.md). A host stands for a ToR with its servers, and an AWGR is a switch without latency or buffer. The simulator of the authors is not public, so we compare with the tables of the paper. In these the goodput is 90.4% of the load wherever the fabric keeps up, and the paper does not say why. Our flows bring 90.4% of the load as well.

## Short flows at full load

The table shows the FCT of flows below 10 kB in epochs at 100% load, the 99th percentile and the mean. Without piggybacking the slots are shorter, and the epoch is as long. The paper names the cluster whose flow sizes it uses, but not the sizes. Ours are those that HPCC published for the same cluster, up to 10 MB. The columns "to 1 MB" have them without larger flows.

| | Parallel, to 1 MB | paper | to 10 MB | Thin-clos, to 1 MB | paper | to 10 MB |
| --- | --- | --- | --- | --- | --- | --- |
| Neither | 518 / 64.1 | 732 / 42.1 | 772 to 805 / 37.2 to 39.4 | 630 / 72.3 | 1,216 / 75.0 | 1,451 to 1,515 / 77.7 to 83.4 |
| Piggybacking | 128 / 9.2 | 419 / 19.9 | 618 to 655 / 24.5 to 26.5 | 238 / 18.4 | 848 / 45.3 | 1,283 to 1,334 / 63.8 to 68.6 |
| Priority | 42.7 / 10.2 | 21.0 / 5.7 | 17.7 to 18.0 / 5.2 | 47.8 / 10.1 | 26.4 / 5.7 | 28.3 to 28.8 / 5.9 to 6.0 |
| Both | 6.5 / 1.7 | 6.0 / 1.6 | 5.4 to 5.5 / 1.7 | 6.8 / 1.7 | 6.5 / 1.6 | 5.8 / 1.7 |

A short flow without priority waits behind the long ones that came before it, and one without piggybacking waits for a match. Each mechanism removes one of these waits. The ranges are over 3 seeds, and "to 1 MB" is one seed. The paper's values lie between ours for both sizes, or within 0.1 epochs of ours. The exception is priority alone in thin-clos, where they are 3% to 8% below ours to 10 MB.

## Load

FCT is the 99th percentile for flows below 10 kB in µs. The goodput is a share of the 400 Gb/s of a ToR.

| Fabric | Load | FCT, paper | margay | Goodput, paper | margay |
| --- | --- | --- | --- | --- | --- |
| Parallel | 10% | 15.3 | 15.3 | 9.1 | 8.9 to 9.0 |
| | 25% | 15.4 | 15.4 | 22.6 | 22.4 to 22.7 |
| | 50% | 15.6 | 15.5 to 15.6 | 45.2 | 44.9 to 45.4 |
| | 75% | 16.3 | 16.0 | 67.5 | 67.0 to 67.4 |
| | 100% | 22.0 | 19.9 to 20.1 | 89.0 | 87.8 to 88.1 |
| Thin-clos | 10% | 13.2 | 13.1 to 13.2 | 9.1 | 8.9 |
| | 25% | 13.4 | 13.3 | 22.5 | 22.2 to 22.5 |
| | 50% | 14.2 | 13.8 to 13.9 | 44.6 | 44.4 to 44.8 |
| | 75% | 17.3 | 16.3 to 16.4 | 66.0 | 65.9 to 66.4 |
| | 100% | 23.8 | 21.3 to 21.4 | 85.6 | 85.7 to 86.0 |

With flows up to 1 MB only, the FCT is 16.9 µs at 75% and 23.8 µs at 100% load in the parallel fabric, and 17.8 and 25.0 µs in thin-clos. The paper's values are again between ours.

## Matching

A ToR that gets several grants for one uplink can accept only one. If n ToRs grant at random, a share of 1 − (1 − 1/n)^n of the grants is accepted: 63.4% in the parallel fabric (n = 128) and 64.4% in thin-clos (n = 16). At full load it is 62.8% and 65.1% to 65.3% in margay.

## The request threshold

A ToR requests uplinks once more than 3 packets of 595 bytes wait, because the slots of 3 epochs carry that many without a match. The paper does not say whether the packet that leaves with the request counts. If it does not, a flow of up to 4 packets goes without a match in 4 epochs, and the 99th percentile FCT at 10% load is 15.3 µs in the parallel fabric and 15.2 µs in thin-clos. If it does, 3 epochs carry such a flow or it is matched, and the FCT is 13.1 and 13.2 µs. The paper has 15.3 and 13.2 µs. We therefore use the first reading for the parallel fabric and the second for thin-clos.

## Differences

- The flow sizes are those of the same cluster by another source, as said above.
- A ToR with nothing to say leaves its slot empty. In the paper it sends a dummy, by which the other end notices a failed link.
- Not run: failed links, incasts, all-to-all traffic, other lengths of the phases, and the variants of appendix A.2. The paper shows most of them in figures only.

## How to run

```console
$ cargo run --release --features mimalloc --example negotiator_2024 -- fabric=parallel load=100
$ cargo run --release --features mimalloc --example negotiator_2024 -- fabric=thin-clos load=100 pb=0 pq=0
```

`pb=0` is without piggybacking and `pq=0` without priority queues. `mb=1` leaves out flows above 1 MB. A run takes about 40 s.
