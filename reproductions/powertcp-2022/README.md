# PowerTCP

[PowerTCP](https://www.usenix.org/conference/nsdi22/presentation/addanki) (Addanki, Michel and Schmid, NSDI 2022) sets the window of a flow from the queue length and its gradient, which switches write into the packets. Figure 4 of the paper compares 6 algorithms under a 10:1 incast. We run the same incast in margay and in the ns-3 that the authors [published](https://github.com/inet-tub/ns3-datacenter). For all 6 algorithms the peak queue agrees within 3% and the average queue within 4%.

## Setup

One host sends to another on the same switch at 25 Gb/s. After 2 ms, 10 more hosts start sending to it at once, and no flow ends. We sample the port to the receiver every 6.96 µs for 2 ms. All flows use RoCEv2 with a window of rate × base RTT, as the authors' script sets it.

The reference is the authors' `powertcp-evaluation-burst` at commit `4dd55d8` with their configuration, run by [ns-3.sh](ns-3.sh). margay is `examples/powertcp_2022.rs` with the preset [`ns3-datacenter-4dd55d8`](../../src/model/presets/ns3-datacenter-4dd55d8.md).

## Results

The table shows the peak queue, the integral of the queue over time, the mean queue in the second millisecond, and the bytes the port could have sent after the first 20 µs but did not. margay has the range over 5 seeds, which decide on ECN marks and on the order of packets that arrive at the same moment.

| Algorithm | Simulator | Peak queue, kB | Queue integral, B·s | Mean after 1 ms, kB | Lost throughput, kB |
| --- | --- | --- | --- | --- | --- |
| HPCC | ns-3 | 543.9 | 61.9 | 1.6 | 354 |
| | margay | 552.6 to 558.1 | 63.1 to 64.6 | 1.3 to 1.5 | 357 to 371 |
| PowerTCP | ns-3 | 312.8 | 47.9 | 2.1 | 11 |
| | margay | 316.1 to 319.4 | 47.6 to 48.3 | 2.1 to 2.2 | 20 to 27 |
| θ-PowerTCP | ns-3 | 216.9 | 17.0 | 1.7 | 50 |
| | margay | 210.4 to 211.5 | 15.9 to 17.0 | 1.7 to 2.0 | 59 to 103 |
| TIMELY | ns-3 | 1,042.3 | 390.0 | 139.9 | 1,043 |
| | margay | 1,042.3 | 394.8 to 396.3 | 138.4 to 140.0 | 1,031 to 1,033 |
| DCQCN | ns-3 | 694.8 | 341.2 | 252.8 | 2,505 |
| | margay | 690.6 to 714.7 | 334.2 to 358.1 | 246.3 to 264.1 | 2,422 to 2,505 |
| DCTCP | ns-3 | 600.5 | 453.7 | 160.8 | 50 |
| | margay | 598.4 to 613.1 | 446.0 to 456.6 | 151.7 to 165.6 | 55 |

Both reproduce the paper's result. PowerTCP and θ-PowerTCP have the smallest queues and lose little throughput. HPCC drains the queue too, but leaves the link idle for a while. DCTCP keeps the link busy with a longer queue, and TIMELY and DCQCN neither control the queue nor keep the link busy.

## The first ACK of a flow

PowerTCP needs 2 ACKs to compute the gradient of a queue. The published code compares the first ACK of a flow with uninitialized memory, so the start of a flow is not deterministic: 3 runs with one configuration had a peak queue of 225.6, 240.9 and 243.1 kB. [ns3-datacenter.patch](../ns3-datacenter.patch) initializes that memory to 0, and every run then has 312.8 kB. The table shows the patched code. `KEEP_HOPS=1` runs it as published. The other 5 algorithms do not read this memory.

## Differences

- margay's telemetry is exact. The INT header of the reference has units of 80 bytes for the queue, 128 bytes for bytes sent and 1 ns for time.
- Not run: the 255:1 incast of Figure 4.

## How to run

```console
$ reproductions/powertcp-2022/ns-3.sh powertcp
$ cargo run --release --features mimalloc --example powertcp_2022 -- powertcp seed=1
```

Both print the time since the start of the incast, the throughput of the port and its queue. The first run of the script fetches ns3-datacenter and builds it in `target/`.
