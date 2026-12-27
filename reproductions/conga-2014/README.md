# CONGA, LetFlow and DRILL

A leaf-spine fabric has a path through every spine switch, and its switches can choose among them by more than a hash. [CONGA](https://people.csail.mit.edu/alizadeh/papers/conga-sigcomm14.pdf) (Alizadeh et al., SIGCOMM 2014) sends each flowlet, a burst of a flow after a pause, over the path whose fullest link is least used: spine and leaf switches write link use into packets, and leaves tell each other what they saw. [LetFlow](https://www.usenix.org/conference/nsdi17/technical-sessions/presentation/vanini) (Vanini et al., NSDI 2017) sends each flowlet over a random path. [DRILL](https://doi.org/10.1145/3098822.3098839) (Ghorbani et al., SIGCOMM 2017) chooses for every packet, by the switch's own queues. On the same flows the mean flow completion time (FCT) of margay agrees with that of ns-3 within 4% in twelve of fourteen cases, ECMP included, and within 9% in the other two.

## What was run

margay is `examples/conga_2014.rs`. The schemes are switch programs, `src/model/program/{conga,flowlet,drill}.rs`, written from the papers. The reference is [ns3-load-balance](https://github.com/snowzjx/ns3-load-balance), the ns-3 of the authors of Hermes (SIGCOMM 2017), at commit `41a13506`. [ns-3.sh](ns-3.sh) fetches it, applies [ns3-load-balance.patch](ns3-load-balance.patch), builds it and prints its flows, which margay reads. The settings are the preset `ns3-load-balance-41a1350`.

Four leaf and four spine switches connect 32 hosts. All links have 10 Gb/s and 10 µs, so the uplinks of a leaf are half as fast as its hosts. Transport is DCTCP. Flows have web search sizes and arrive as a Poisson process for 0.3 s, at 40% or 70% of the capacity between the leaves. A flowlet starts after 500 µs without a packet. In the cases with one slow link, the link between the first leaf and the first spine has a fifth of the speed.

## Results

FCT in milliseconds. ns-3 has one run, and margay a range over three seeds, over the flows that ended in all four.

| Links | Load | Scheme | Mean, ns-3 | Mean, margay | Up to 100 kB, ns-3 | Up to 100 kB, margay | 99th, ns-3 | 99th, margay |
| --- | --- | --- | --- | --- | --- | --- | --- | --- |
| all equal | 0.4 | ECMP | 4.29 | 4.23 to 4.49 | 0.48 | 0.46 to 0.48 | 50.6 | 47.6 to 56.5 |
| all equal | 0.4 | LetFlow | 4.24 | 4.37 to 4.67 | 0.46 | 0.46 to 0.49 | 45.2 | 46.9 to 57.3 |
| all equal | 0.4 | CONGA | 3.27 | 3.39 to 3.48 | 0.37 | 0.37 to 0.38 | 36.3 | 36.7 to 40.7 |
| all equal | 0.4 | DRILL | 5.77 | 5.79 to 5.82 | 0.34 | 0.30 to 0.31 | 80.7 | 72.3 to 76.1 |
| all equal | 0.7 | ECMP | 9.25 | 8.40 to 9.48 | 0.73 | 0.72 to 0.73 | 97.8 | 93.0 to 116.2 |
| all equal | 0.7 | LetFlow | 8.82 | 8.73 to 9.60 | 0.72 | 0.73 to 0.75 | 97.6 | 102.8 to 117.8 |
| all equal | 0.7 | CONGA | 6.53 | 6.35 to 6.54 | 0.53 | 0.55 to 0.58 | 71.9 | 68.7 to 79.4 |
| all equal | 0.7 | DRILL | 10.79 | 9.75 to 9.89 | 0.44 | 0.37 | 136.0 | 120.4 to 124.3 |
| one slow | 0.4 | ECMP | 11.66 | 12.73 to 17.67 | 0.94 | 0.85 to 1.02 | 259.8 | 267.7 to 469.4 |
| one slow | 0.4 | LetFlow | 5.78 | 5.45 to 5.94 | 0.60 | 0.62 to 0.65 | 61.2 | 63.3 to 67.4 |
| one slow | 0.4 | CONGA | 3.85 | 3.93 to 4.13 | 0.40 | 0.41 | 39.5 | 43.5 to 46.0 |
| one slow | 0.7 | ECMP | 14.73 | 14.70 to 17.85 | 1.39 | 1.30 to 1.42 | 324.6 | 277.3 to 370.5 |
| one slow | 0.7 | LetFlow | 11.76 | 11.89 to 12.16 | 0.86 | 0.90 to 0.97 | 142.9 | 132.2 to 149.6 |
| one slow | 0.7 | CONGA | 9.83 | 9.51 to 9.65 | 0.70 | 0.76 | 121.8 | 109.5 to 129.6 |

Both simulators rank the schemes alike. CONGA has the lowest mean in every case, 21% to 29% below ECMP with equal links. LetFlow gains little or nothing over ECMP there, and with one slow link at 40% load it halves the mean of ECMP. DRILL has the shortest FCTs for flows up to 100 kB and the highest mean, because TCP takes packets that arrive out of order for lost. Its paper puts a buffer that restores the order below TCP at the receiver, which neither simulator has here.

## What the reference does not do

- An ACK for a segment that arrived before is commented out in its receiver, with the note "TODO Check". RFC 9293 asks for one. Where packets arrive out of order this matters: with that ACK each needless retransmission brings one more duplicate ACK, and three of them bring the next one. margay leaves the ACK out too, `ack_duplicates: false`. With it, DRILL's mean at 40% load is 8.0 to 8.4 ms in place of 5.8.
- A sender leaves its loop after two segments, so a first window of 10 is 2 in effect. margay has the same limit, `max_burst: 2`.
- CONGA erases entries of a map while it goes over them, and reads one that may be missing. Built with GCC 13 it crashes. The patch corrects both.

## Differences

- DRILL keeps the best queue of last time in mind. The reference keeps one for each destination host, margay one for each destination leaf, as the paper does for each set of next hops. At 70% load margay's mean is 7% to 9% lower on three sets of flows. With one for each host it is 2% lower.
- For flows up to 100 kB under DRILL the mean is 9% to 16% lower in margay. This is not traced. Under ECMP it agrees within 2%.
- With one slow link ECMP depends most on the seed, because a few long flows that hash onto that link decide the mean. In one run of three at 40% load, 4 of 1,384 flows had not ended after 0.8 s.
- The CONGA paper's own results are measurements on a testbed with TCP CUBIC and are not compared. Its finding that a failed link hurts ECMP far more than CONGA holds here.

## Time taken

The table shows wall time for the whole program with CONGA, on one core of the machine of [performance.md](../../docs/performance.md): the best of three runs of margay, one of ns-3.

| Load | ns-3 | margay | Ratio |
| --- | --- | --- | --- |
| 0.4 | 53.1 s | 1.34 s | 40 |
| 0.7 | 130.7 s | 2.81 s | 47 |

## To run it again

```console
$ reproductions/conga-2014/ns-3.sh Conga 0.4 >flows.txt
$ cargo run --release --features mimalloc --example conga_2014 -- flows.txt lb=conga until=800 seed=1
$ reproductions/conga-2014/ns-3.sh Conga 0.4 true >flows-slow.txt
$ cargo run --release --features mimalloc --example conga_2014 -- flows-slow.txt lb=conga until=800 seed=1
```
