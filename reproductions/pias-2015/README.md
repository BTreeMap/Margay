# PIAS

[PIAS](https://www.usenix.org/conference/nsdi15/technical-sessions/presentation/bai) (Bai et al., NSDI 2015) brings the FCT of short flows close to that of [pFabric](../pfabric-2013/README.md) on commodity switches, without knowing how long a flow is. Every flow begins in the highest of 8 priority classes and goes down a class each time it has sent more than a threshold. Hosts run DCTCP, and a switch marks by the queue length of the whole port. We run it in margay and in the authors' ns-2, beside DCTCP, pFabric and LAS, which is pFabric by the bytes that a flow has sent. On the same flows the mean FCT agrees within 1.7%, and within 2.3% for pFabric. With as many flows as in the paper, margay finds its results for web search too.

## Comparison with the authors' ns-2

The reference is [PIAS-NS2](https://github.com/HKUST-SING/PIAS-NS2) at commit `5fb5867c`, which contains the pFabric code of its authors. [ns-2.sh](ns-2.sh) builds it on ns-2.35 and runs it on flows from a file ([leaf-spine.tcl](leaf-spine.tcl)). margay is `examples/pfabric_2013.rs` with `paper=pias-2015` and the preset [`pias-2015`](../../src/model/presets/pias-2015.md).

Both simulate the paper's network: 144 hosts at 10 Gb/s, 9 leaf switches, 4 spine switches with 40 Gb/s links, 20 µs per host link, an RTT of 85.2 µs and 360 kB per port. Switches spray packets. Flows arrive as a Poisson process for 100 to 150 ms. The thresholds are those of the authors for each load and workload.

| Workload, load | Scheme | Mean FCT, ns-2 | margay | Mean up to 100 kB, ns-2 | margay | Mean above 10 MB, ns-2 | margay |
| --- | --- | --- | --- | --- | --- | --- | --- |
| Web search, 80%, 8,537 flows | PIAS | 5.33 ms | 5.29 ms | 146 µs | 147 µs | 64.1 ms | 64.7 ms |
| | DCTCP | 5.85 ms | 5.97 ms | 226 µs | 231 µs | 68.8 ms | 69.6 ms |
| | LAS | 6.72 ms | 6.64 ms | 116 µs | 115 µs | 84.8 ms | 84.0 ms |
| | pFabric | 4.90 ms | 4.84 ms | 114 µs | 113 µs | 76.7 ms | 75.2 ms |
| Web search, 90%, 9,629 flows | PIAS | 6.23 ms | 6.23 ms | 147 µs | 146 µs | 71.9 ms | 72.8 ms |
| | DCTCP | 6.87 ms | 7.02 ms | 242 µs | 253 µs | 77.3 ms | 77.7 ms |
| | LAS | 7.99 ms | 7.92 ms | 116 µs | 116 µs | 92.6 ms | 92.1 ms |
| | pFabric | 5.58 ms | 5.52 ms | 115 µs | 113 µs | 84.3 ms | 83.9 ms |
| Data mining, 80%, 2,848 flows | PIAS | 10.82 ms | 10.83 ms | 89 µs | 89 µs | 253 ms | 254 ms |
| | DCTCP | 10.78 ms | 10.79 ms | 116 µs | 116 µs | 251 ms | 252 ms |
| | LAS | 10.87 ms | 10.85 ms | 88 µs | 88 µs | 255 ms | 255 ms |
| | pFabric | 8.73 ms | 8.71 ms | 88 µs | 88 µs | 204 ms | 204 ms |

At 50% load the mean FCTs are as close. A flow alone in the network takes the same time in both, to the nanosecond. The 99th percentile up to 100 kB is within 5% for DCTCP and LAS. For PIAS it is 4% to 11% higher in margay under web search, and for pFabric up to 14% lower.

The code of the authors differs from what one would write from the paper in 2 places, and both matter for short flows:

- DCTCP begins with α = 0, not 1. With 1, as in Linux, the first marks halve the window, queues are shorter, and under PIAS at 50% load flows up to 100 kB are 9% faster than in ns-2.
- ns-2 counts the window from the first segment that is not acknowledged. If packets arrive out of order, a sender waits although later ones have arrived. If margay counts only what is in flight, as SACK allows, flows up to 100 kB take 11% longer under DCTCP at 80% load.

## Comparison with the paper

The text of the paper has a few numbers, here from its [extended version](https://home.cse.ust.hk/~kaichen/papers/pias-ton17.pdf) of 2017. A run of the paper has 100,000 flows, and one of margay 100,918.

| Mean FCT of PIAS | Paper | margay |
| --- | --- | --- |
| Against LAS, web search, 90% load | 37% lower | 40% lower |
| Against LAS, web search, 90% load, above 10 MB | 55% lower | 58% lower |
| Against DCTCP, up to 100 kB | up to about 50% lower | 58% lower for web search at 90% load, and 53% for data mining at 80% |
| Against DCTCP, above 10 MB | slightly lower | 9% and 6% lower |
| Against pFabric, data mining, up to 100 kB | 1.1% higher | 1.2% higher at 80% load |

Under LAS a long flow waits for every flow that has sent less. Under PIAS all long flows end in the last class, which sends packets in the order of their arrival. The difference grows with the length of a run: with the 9,629 flows of the first table the mean FCT is 22% below that of LAS.

## Differences

- In ns-2 the 8 classes of a port share 360 kB. In margay each has as much.
- A flow that finds the connection between its hosts busy opens a new one, and in ns-2 that takes a handshake. Under web search at 80% load 74 to 102 of the 4,722 flows up to 100 kB do so. Without them the 99th percentile of pFabric is the same in both.
- Without them the 99th percentile up to 100 kB is 14% higher in margay than in ns-2 for PIAS, and 13% for DCTCP. This is not traced.
- L2DCT, the runs with an oversubscribed fabric and with 2 workloads at a time, and the testbed are not reproduced.

## How to run

```console
$ cargo run --release --features mimalloc --example pfabric_2013 -- paper=pias-2015 scheme=pias load=800 ms=100 write=flows.txt each=1
$ reproductions/pias-2015/ns-2.sh flows.txt scheme=pias load=800
$ cargo run --release --features mimalloc --example pfabric_2013 -- paper=pias-2015 scheme=las load=900 ms=1040
```

`scheme` is pias, dctcp, las or pfabric in both. The thresholds of PIAS are there for 50% to 90% load.
