# MPTCP

[MPTCP in datacenters](https://doi.org/10.1145/2018436.2018467) (Raiciu et al., SIGCOMM 2011) splits a flow into subflows that ECMP maps to different paths, and couples their congestion windows so that traffic moves to the less congested ones. We run it in margay and in htsim, the simulator of its authors, on the same flows and paths. The mean goodput of a permutation differs by at most 1.5 points with 1, 2, 4 and 8 subflows. In both simulators single-path TCP uses about half of a fat tree, and 8 subflows use 96% to 97% of it.

## Permutation

Both simulate the paper's fat tree: 128 hosts, 80 eight-port switches and links of 100 Mb/s, with 1 µs per link. The paper does not give the buffers. We take htsim's defaults: 100 packets of 1,500 bytes per port, an initial window of 10 segments and a minimum RTO of 250 ms. Every host has one endless flow to another host. Subflow n of a flow takes the same path in both. htsim is [csg-htsim](https://github.com/Broadcom/csg-htsim) at commit `841d9e7` with [csg-htsim.patch](../csg-htsim.patch), run by [htsim.sh](htsim.sh). margay is `examples/mptcp_2011.rs` with the preset [`csg-htsim-841d9e7`](../../src/model/presets/csg-htsim-841d9e7.md).

We measure goodput from 2 s to 6 s as a share of the link. The table covers the 640 flows of 5 permutations. Coupled subflows run LIA (RFC 6356), and uncoupled ones NewReno each.

| Subflows | Mean goodput, htsim | margay | Flows with 90% or more, htsim | margay | Flows below 50%, htsim | margay |
| --- | --- | --- | --- | --- | --- | --- |
| 1 | 52.3% | 51.7% | 8% | 8% | 53% | 54% |
| 2 | 68.7% | 68.0% | 21% | 19% | 19% | 21% |
| 4 | 86.6% | 86.0% | 49% | 51% | 1% | 1% |
| 8 | 97.2% | 95.7% | 89% | 92% | 0 | 0 |
| 8, uncoupled | 96.5% | 96.1% | 90% | 96% | 0 | 0 |

The goodputs of single flows agree too: with 1 subflow the correlation between the simulators is 0.93 to 0.95 in each of the 5 permutations.

This is what the paper reports (Section 4.2, Figures 2 and 3). Single-path TCP gets less than half of the capacity, and some flows less than 10% of theirs. It takes about 8 subflows to use the network. Then most flows get at least 90%, and none less than 50%.

Three differences between the simulators matter:

- An ACK in htsim returns to the sender without a queue. In margay it shares the links with the data of the opposite direction and takes 2.6% of them. A flow that is alone on its links gets 97.4% there and 100% in htsim.
- A port in htsim drops at random when 97 to 99 packets are queued. Ports in margay drop at the tail, which can lock a flow out: the slowest of the 640 single-path flows gets 2.4% of its link, and 9.8% in htsim. After each RTO its segment meets a full queue at the first switch, which a flow at line rate keeps full.
- htsim checks its timers every 10 ms, has a first RTO of 3 s, and ends slow start at 100 packets.

## Short flows beside long ones

In Section 4.3.5 of the paper a third of the hosts of a fat tree with 4:1 oversubscription send for ever, and the others send flows of 70 kB with single-path TCP, one every 200 ms on average. The question is what the long flows do to the short ones. The paper does not say how many hosts there are, and gives neither link speeds nor buffers nor timers. We use 512 hosts, 100 Mb/s and the parameters from above, for 20 s. Ranges are over 5 seeds. The FCTs are of the flows that end within the 20 s. With seed 1 that is all but 58 to 147 of 33,858, about as many as are under way at any time.

| Long flows | FCT of short flows, paper | margay | Core utilization, paper | margay |
| --- | --- | --- | --- | --- |
| TCP | 78 ± 108 ms | 38 to 40 ± 58 to 64 ms | 25% | 48% to 54% |
| MPTCP, 8 subflows | 97 ± 106 ms | 50 to 55 ± 50 to 52 ms | 62% | 76% to 85% |
| 8 uncoupled subflows | 152 ± 158 ms | 95 to 105 ± 104 to 108 ms | 65% | 76% to 85% |

The order is the paper's. With LIA the long flows use more of the core than TCP does, and short flows take 25% to 38% longer, 24% in the paper. Uncoupled subflows use no more of it, and beside them short flows take 2.4 to 2.6 times as long, 1.9 times in the paper. The FCTs vary less beside MPTCP than beside TCP in both. The absolute numbers depend on what the paper leaves open. With seed 1 and 50 packets of buffer short flows take 7% longer beside MPTCP than beside TCP, and with 200 packets 47%.

## How to run

```console
$ reproductions/mptcp-2011/htsim.sh perm.cm 8 lia
$ cargo run --release --features mimalloc --example mptcp_2011 -- permutation 8 perm.cm subflows=8 cc=lia
$ cargo run --release --features mimalloc --example mptcp_2011 -- short subflows=8 cc=lia seed=1
```

The first run of the script fetches csg-htsim and builds it in `target/`. The flows come from its generator, `python3 target/csg-htsim/sim/datacenter/connection_matrices/gen_permutation.py perm.cm 128 128 2000000 0 1`, with seeds 1 to 5. The script takes the seed for htsim's random drops as its fourth argument, and we gave it the seed of the permutation. `cc=reno` leaves the subflows uncoupled.
