# PowerTCP

[PowerTCP](https://www.usenix.org/conference/nsdi22/presentation/addanki) (Addanki, Michel and Schmid, NSDI 2022) sets a flow's window from the product of the queue and its rate of change, which each switch writes into the packets. Figure 4 of the paper sends an incast through one port and compares six algorithms. The authors [published](https://github.com/inet-tub/ns3-datacenter) their ns-3. On the same incast the peak queue in margay is within 3% of theirs for all six, and the queue over the whole time within 2%.

## What was run

margay is `examples/powertcp_2022.rs` with the preset `ns3-datacenter-4dd55d8`. The reference is the authors' `powertcp-evaluation-burst` at commit `4dd55d8` with their configuration, run by [ns-3.sh](ns-3.sh).

One host sends to another on the same switch at 25 Gb/s. 2 ms later ten more hosts begin to send to it at once, each with a flow that does not end. The port to the receiver is sampled every 6.96 µs for 2 ms. All flows use RoCEv2 with a window of what their rate sends in a base RTT, as the authors' script sets it.

## Results

The table gives the largest queue at the port, the area under the queue, its mean in the second millisecond, and the bytes the port could have sent from 20 µs on and did not.

| Algorithm | Simulator | Peak queue, kB | Queue over time, B·s | Mean after 1 ms, kB | Not sent, kB |
| --- | --- | --- | --- | --- | --- |
| HPCC | ns-3 | 543.9 | 61.9 | 1.6 | 354 |
| | margay | 540.6 | 61.3 | 1.4 | 368 |
| PowerTCP | ns-3 | 312.8 | 47.9 | 2.1 | 11 |
| | margay | 315.0 | 47.8 | 2.2 | 25 |
| θ-PowerTCP | ns-3 | 216.9 | 17.0 | 1.7 | 50 |
| | margay | 210.4 | 16.7 | 1.7 | 78 |
| TIMELY | ns-3 | 1,042.3 | 390.0 | 139.9 | 1,043 |
| | margay | 1,042.3 | 395.4 | 138.8 | 1,029 |
| DCQCN | ns-3 | 694.8 | 341.2 | 252.8 | 2,505 |
| | margay | 684.3 | 336.4 | 250.3 | 2,488 |
| DCTCP | ns-3 | 600.5 | 453.7 | 160.8 | 50 |
| | margay | 591.1 | 447.9 | 161.5 | 55 |

Both give the paper's result. PowerTCP and θ-PowerTCP have the smallest queue and lose the least throughput after it. HPCC drains the queue as well but leaves the port idle for a while, and TIMELY and DCQCN neither hold the queue down nor keep the port busy.

A run takes 0.44 s in ns-3 and 7 ms in margay, one thread each.

## The first ACK of a flow

PowerTCP takes the change of a queue from two ACKs. In the published code the first ACK of a flow is compared with memory that nothing has written, so what a flow does first depends on what was there. Three runs with one configuration gave a peak queue of 225.6, 240.9 and 243.1 kB. [ns3-datacenter.patch](../ns3-datacenter.patch) sets that memory to zero, and every run then gives 312.8 kB. The table has the patched runs. `KEEP_HOPS=1` runs the code as it was published.

The other five algorithms do not read the memory.

## Differences

- DCQCN and DCTCP peak 1.5% lower in margay. Both read random marks, and margay draws other numbers.
- margay's telemetry is exact. The header of the reference rounds a queue to 80 bytes, bytes sent to 128 and time to 1 ns.
- Figure 4 also has an incast of 255 flows, which was not run.

## To run it again

```console
$ reproductions/powertcp-2022/ns-3.sh powertcp
$ cargo run --release --features mimalloc --example powertcp_2022 -- powertcp
```

Both print the time since the burst, the throughput of the port and its queue. The first run of the script fetches ns3-datacenter and builds it in `target/`.
