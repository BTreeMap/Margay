# dcPIM

[dcPIM](https://doi.org/10.1145/3544216.3544235) (Cai et al., SIGCOMM 2022) matches senders with receivers before they send, by the Parallel Iterative Matching of crossbar schedulers. In 4 rounds of requests, grants and accepts each host fills up to 4 channels, while the data of the matching before is on its way. A flow of up to 1 BDP needs no channel and is sent at once. We run dcPIM in margay and in the authors' simulator on the same flows of 3 workloads. The mean flow completion time (FCT) agrees within 0.3%, and short flows take 2% to 3% longer than alone in the network, where the paper has 3% to 4%.

## Setup

The network is the paper's: 144 hosts at 100 Gb/s, 9 leaf switches, 4 spine switches with 400 Gb/s links, an RTT of 5.8 µs and 500 kB per port. Flows arrive as a Poisson process at 60% load. Their sizes follow IMC10, web search and data mining. FCT is normalized to that of the flow in an idle network.

margay is `examples/pfabric_2013.rs` with `paper=dcpim-2022 scheme=dcpim` and the preset [`dcpim-2022`](../../src/model/presets/dcpim-2022.md). The reference is the [simulator of the authors](https://github.com/Neetanol/dcPIM) at commit `687c7d69`, which is made from that of [pHost](../phost-2015/README.md). [dcpim.sh](dcpim.sh) runs it with the parameters of its own script.

## Comparison with the authors' simulator

| | IMC10 | Web search | Data mining |
| --- | --- | --- | --- |
| Flows | 55,207 | 12,867 | 14,322 |
| Mean normalized FCT, ideal | 1.144 | 1.202 | 1.014 |
| dcPIM, authors' simulator | 1.477 | 1.863 | 1.232 |
| margay | 1.481 | 1.864 | 1.232 |
| Mean up to 1 BDP, authors' simulator | 1.034 | 1.032 | 1.019 |
| margay | 1.033 | 1.031 | 1.019 |
| 99th percentile up to 1 BDP, authors' simulator | 1.098 | 1.112 | 1.069 |
| margay | 1.092 | 1.113 | 1.066 |
| Mean above 1 BDP, authors' simulator | 3.48 | 2.73 | 2.23 |
| margay | 3.51 | 2.73 | 2.23 |

The ideal is a central scheduler that always serves the flow with the least left. For flows of up to 1 BDP the paper gives a mean of 1.03 to 1.04 and a 99th percentile of 1.09 to 1.16.

The hard case for a matching is that every host sends to every other. We start 730 kB for each of the 20,592 pairs at once. The last flow ends after 10.56 ms in margay and after 10.59 ms in the authors' simulator, so on average 81% of the capacity is used. From 70% to 90% of the flows on, it is 91% and 92%. The paper reports 93.5% with long flows.

## Differences

- The authors' simulator sends the newest token of a flow first, so an old one can expire and its packet has to wait for another. margay sends the oldest first. A flow of 4.4 MB alone takes 392 to 432 µs in margay and 429 to 453 µs there, by the point of a matching at which it starts.
- In the authors' simulator a sender can take back channels that receivers have accepted beyond its 4. margay has no message for that.
- In both a lost announcement or ACK of a flow is not sent again. Nothing is lost in these runs.
- The largest load that dcPIM sustains, its behavior beside incasts, and the other topologies of the paper are not measured.

## How to run

```console
$ cargo run --release --features mimalloc --example pfabric_2013 -- paper=dcpim-2022 scheme=dcpim workload=imc10 ms=10 write=flows.txt each=1
$ reproductions/dcpim-2022/dcpim.sh flows.txt
```
