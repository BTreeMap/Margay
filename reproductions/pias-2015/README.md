# PIAS

[PIAS](https://www.usenix.org/conference/nsdi15/technical-sessions/presentation/bai) (Bai et al., NSDI 2015) brings the FCT of short flows close to that of [pFabric](../pfabric-2013/README.md) on commodity switches, without knowing how long a flow is. Every flow begins in the highest of 8 priority classes and goes down a class each time it has sent more than a threshold. Hosts run DCTCP, and a switch marks by the queue length of the whole port. We run it in margay and in the authors' ns-2, beside DCTCP, pFabric and LAS, which is pFabric by the bytes that a flow has sent. On the same flows the mean FCT agrees within 1.9%, and within 3.4% for pFabric. The 99th percentile for short flows agrees within 2.4%. With as many flows as in the paper, margay finds its results for web search too.

## Comparison with the authors' ns-2

The reference is [PIAS-NS2](https://github.com/HKUST-SING/PIAS-NS2) at commit `5fb5867c`, which contains the pFabric code of its authors. [ns-2.sh](ns-2.sh) builds it on ns-2.35 and runs it on flows from a file ([leaf-spine.tcl](leaf-spine.tcl)). margay is `examples/pfabric_2013.rs` with `paper=pias-2015` and the preset [`pias-2015`](../../src/model/presets/pias-2015.md).

Both simulate the paper's network: 144 hosts at 10 Gb/s, 9 leaf switches, 4 spine switches with 40 Gb/s links, 20 µs per host link, an RTT of 85.2 µs and 360 kB per port. Switches spray packets. Flows arrive as a Poisson process for 100 to 150 ms. The thresholds are those of the authors for each load and workload.

| Workload, load | Scheme | Mean FCT, ns-2 | margay | Mean up to 100 kB, ns-2 | margay | Mean above 10 MB, ns-2 | margay |
| --- | --- | --- | --- | --- | --- | --- | --- |
| Web search, 80%, 8,537 flows | PIAS | 5.33 ms | 5.26 ms | 146 µs | 141 µs | 64.1 ms | 64.2 ms |
| | DCTCP | 5.85 ms | 5.80 ms | 226 µs | 222 µs | 68.8 ms | 68.2 ms |
| | LAS | 6.72 ms | 6.59 ms | 116 µs | 114 µs | 84.8 ms | 83.8 ms |
| | pFabric | 4.90 ms | 4.78 ms | 114 µs | 113 µs | 76.7 ms | 75.1 ms |
| Web search, 90%, 9,629 flows | PIAS | 6.23 ms | 6.19 ms | 147 µs | 141 µs | 71.9 ms | 72.0 ms |
| | DCTCP | 6.87 ms | 6.87 ms | 242 µs | 239 µs | 77.3 ms | 77.0 ms |
| | LAS | 7.99 ms | 7.86 ms | 116 µs | 114 µs | 92.6 ms | 91.9 ms |
| | pFabric | 5.58 ms | 5.46 ms | 115 µs | 113 µs | 84.3 ms | 83.3 ms |
| Data mining, 80%, 2,848 flows | PIAS | 10.82 ms | 10.85 ms | 89 µs | 89 µs | 253 ms | 254 ms |
| | DCTCP | 10.78 ms | 10.78 ms | 116 µs | 116 µs | 251 ms | 251 ms |
| | LAS | 10.87 ms | 10.84 ms | 88 µs | 88 µs | 255 ms | 255 ms |
| | pFabric | 8.73 ms | 8.70 ms | 88 µs | 88 µs | 204 ms | 204 ms |

At 50% load the mean FCTs are as close, and pFabric's is 3.4% lower in margay. A flow alone in the network takes the same time in both, to the nanosecond.

A flow that finds the connection between its hosts busy opens a new one, and in ns-2 that takes a handshake. Under web search at 80% load 74 to 102 of the 4,722 flows up to 100 kB do so. Without them the 99th percentile up to 100 kB agrees within 2.4% under DCTCP and within 0.5% under the others:

| 99th percentile up to 100 kB | PIAS, ns-2 | margay | DCTCP, ns-2 | margay | LAS, ns-2 | margay | pFabric, ns-2 | margay |
| --- | --- | --- | --- | --- | --- | --- | --- | --- |
| Web search, 50% | 298 µs | 299 µs | 398 µs | 392 µs | 168 µs | 168 µs | 162 µs | 163 µs |
| Web search, 80% | 319 µs | 319 µs | 467 µs | 464 µs | 186 µs | 186 µs | 166 µs | 165 µs |
| Web search, 90% | 315 µs | 316 µs | 478 µs | 490 µs | 186 µs | 186 µs | 166 µs | 166 µs |
| Data mining, 80% | 160 µs | 160 µs | 254 µs | 259 µs | 149 µs | 150 µs | 150 µs | 150 µs |

This takes 4 rules of the authors' code that the paper does not give:

- DCTCP begins with α = 60/1,024 and not with 1 as in Linux, because the SYN ACK counts as marked.
- cwnd grows by 1 packet once as many ACKs have come as it has packets. Marked ACKs count too, except for the first of several in a row.
- A connection without a flow for an RTO begins again with the initial window of 70 packets, even where its window was smaller. Without this rule the 99th percentile is 5% higher under PIAS.
- The window counts from the first segment that is not acknowledged. If packets arrive out of order, a sender waits although later ones have arrived.

## Comparison with the paper

The text of the paper has a few numbers, here from its [extended version](https://home.cse.ust.hk/~kaichen/papers/pias-ton17.pdf) of 2017. A run of the paper has 100,000 flows, and one of margay 100,918.

| Mean FCT of PIAS | Paper | margay |
| --- | --- | --- |
| Against LAS, web search, 90% load | 37% lower | 42% lower |
| Against LAS, web search, 90% load, above 10 MB | 55% lower | 59% lower |
| Against DCTCP, up to 100 kB | up to about 50% lower | 54% lower for web search at 90% load, and 52% for data mining at 80% |
| Against DCTCP, above 10 MB | slightly lower | 14% and 6% lower |
| Against pFabric, data mining, up to 100 kB | 1.1% higher | 0.9% higher at 80% load |

Under LAS a long flow waits for every flow that has sent less. Under PIAS all long flows end in the last class, which sends packets in the order of their arrival. The difference grows with the length of a run: with the 9,629 flows of the first table the mean FCT is 21% below that of LAS.

## Differences

- In ns-2 the 8 classes of a port share 360 kB. In margay each has as much, so a short flow never finds the buffer full of packets of long ones. Under PIAS at 80% and 90% load 8 and 10 of the flows up to 100 kB have a timeout in ns-2, and none in margay. That is most of the difference between the means of these flows.
- L2DCT, the runs with an oversubscribed fabric and with 2 workloads at a time, and the testbed are not reproduced.

## How to run

```console
$ cargo run --release --features mimalloc --example pfabric_2013 -- paper=pias-2015 scheme=pias load=800 ms=100 write=flows.txt each=1
$ reproductions/pias-2015/ns-2.sh flows.txt scheme=pias load=800
$ cargo run --release --features mimalloc --example pfabric_2013 -- paper=pias-2015 scheme=las load=900 ms=1040
```

`scheme` is pias, dctcp, las or pfabric in both. The thresholds of PIAS are there for 50% to 90% load.
