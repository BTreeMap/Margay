# Opera

[Opera](https://www.usenix.org/conference/nsdi20/presentation/mellette) (Mellette et al., NSDI 2020) connects racks by rotors, optical circuit switches that go through fixed matchings whatever the traffic. They change one at a time, so at every moment the circuits of the others form an expander, and short flows cross it over several racks without waiting. On the authors' web search flows the median flow completion time (FCT) of margay and of the authors' simulator differ by at most 1% and the means by at most 3%, and margay takes 10% to 43% of the time.

## What was run

margay is `examples/opera_2020.rs`, which reads the topology and flow files of the authors. The reference is [opera-sim](https://github.com/TritonNetworking/opera-sim) at commit `c0986138`, an htsim, with the settings of its script for Figure 9. [opera-sim.sh](opera-sim.sh) fetches it, applies [opera-sim.patch](opera-sim.patch) and runs it. The settings are the preset `opera-sim-c098613`.

The network has 648 hosts in 108 racks at 10 Gb/s and six rotors, with 500 ns between racks. A rotor changes every 363 µs and is dark for 10 µs of it, and the schedule starts over after 6.534 ms. All flows use NDP with a first window of 20 packets and queues of 8. They come from the authors' files for Figure 9: web search sizes, arriving as a Poisson process at 1%, 5% and 10% load. The topology file has one path for each pair of racks and each time slice. With `paths=1` margay sends every packet over that path, as the reference does.

The first switch writes into a packet the time slice in which it came into the network, and every switch after it keeps to the routes of that slice. In 200 ms at 1% load and 100 ms at 5% and 10%, no packet in margay met a dark circuit.

## Results

The table gives the FCT in microseconds of the flows that ended in both simulators. The last column is the median, over flows, of a flow's FCT in margay over its FCT in opera-sim.

| Load | Flows | Number | Mean, opera-sim | Mean, margay | 99th, opera-sim | 99th, margay | Median ratio |
| --- | --- | --- | --- | --- | --- | --- | --- |
| 1% | up to 10 kB | 136 | 16.6 | 16.6 | 48.0 | 40.1 | 1.000 |
| | up to 100 kB | 325 | 53.0 | 52.7 | 133.6 | 125.9 | 1.000 |
| | up to 1 MB | 148 | 403.7 | 403.3 | 675.3 | 671.3 | 1.000 |
| | larger | 266 | 5,045.9 | 5,046.0 | 26,197.6 | 26,275.1 | 1.000 |
| 5% | up to 10 kB | 304 | 25.2 | 25.1 | 100.0 | 87.6 | 1.000 |
| | up to 100 kB | 827 | 78.6 | 78.3 | 215.8 | 234.2 | 1.000 |
| | up to 1 MB | 358 | 573.2 | 570.3 | 1,503.6 | 1,486.3 | 0.998 |
| | larger | 635 | 6,575.9 | 6,512.2 | 35,132.8 | 34,756.4 | 0.996 |
| 10% | up to 10 kB | 667 | 47.7 | 46.3 | 172.7 | 220.3 | 0.998 |
| | up to 100 kB | 1,772 | 135.4 | 133.9 | 403.7 | 412.5 | 0.998 |
| | up to 1 MB | 718 | 1,008.2 | 975.0 | 2,958.4 | 2,731.0 | 0.990 |
| | larger | 1,178 | 10,181.9 | 9,885.2 | 52,002.5 | 51,479.7 | 0.986 |

At 1% load 449 of 875 flows have the same FCT to the last digit that opera-sim prints: the paths, the circuits and the timing of every packet agree.

Without `paths=1` margay works out all shortest paths over the circuits of the moment and sprays packets over them. At 10% load the mean FCT is then 13% below that of opera-sim with one path.

## A pacer for each flow

In the published program every flow has a pull pacer of its own, so two flows to one host are pulled at twice the speed of its link. A comment in its `ndp.cpp` says that flows to one host must share one. The patch makes them share, and that is what the table has. As published, `PACER_PER_FLOW=1` in the script, the mean FCT at 10% load is 4% higher, and margay's is 7% below it.

## Differences

- At 10% load flows above 100 kB end 1% earlier in margay at the median, and 3% earlier on average. This is not traced. opera-sim serves 640 bytes of headers and then 1,500 of data while a port has both, where margay always serves headers first.
- The authors' published FCTs for Figure 9 use five paths for each pair of racks and a topology file that is not in the repository. They are not compared.
- The paper finds that Opera carries this workload up to 10% load as fast as a folded Clos and an expander of the same cost do. Those two networks were not run.
- RotorLB, which sends bulk flows only when their direct circuit is up, is not written.

## Time taken

The table shows wall time for the whole program, one run each, on one core of the machine of [performance.md](../../docs/performance.md).

| Load | Simulated | opera-sim | margay | Ratio |
| --- | --- | --- | --- | --- |
| 1% | 200 ms | 34.8 s | 3.5 s | 9.9 |
| 5% | 100 ms | 36.9 s | 12.1 s | 3.1 |
| 10% | 100 ms | 85.4 s | 36.8 s | 2.3 |

The links of a host have no delay here, so the threads of a parallel run have little time in hand: with two, margay takes 34 s for the last row.

## To run it again

```console
$ reproductions/opera-2020/opera-sim.sh 10 100 >opera.txt
$ cargo run --release --features mimalloc --example opera_2020 -- target/opera-sim/topologies/dynexp_N=108_k=12_1path.txt \
      target/opera-sim/Figure9_websearch/opera/traffic_gen/flows_10percLLload_1sec_648hosts.htsim \
      until=100 paths=1 >margay.txt
```

Both print a line for each flow that ended: source, destination, bytes, FCT and start in milliseconds.
