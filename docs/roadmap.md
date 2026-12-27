# Roadmap

Items are in order of work, without dates.

## Versions

0.1.0 is the version whose interfaces are meant to last: a study written against it builds against every 0.1. Before it come the 2 mechanisms that may still change an interface: buffer management by a switch program (ABM), and a flow over several subflows (MPTCP).

1.0 is the version to rely on. The bar is 30 to 50 reproduced papers and standards. [26 are done](../reproductions/README.md).

## Reproductions

1. [ABM](https://doi.org/10.1145/3544216.3544252), SIGCOMM 2022, against the authors' ns-3: active buffer management on 256 hosts, 4:1 oversubscribed.
2. [MPTCP](https://doi.org/10.1145/2018436.2018467), SIGCOMM 2011, against htsim: with 8 subflows most flows of a permutation on 128 hosts get 90% of their link, where TCP with ECMP gets less than half of the capacity.
3. IRN and ExpressPass.
4. The collectives of the MRC paper over RoCEv2.

## Models

1. Several circuit switches side by side, and paths over more than one circuit. Then results for reconfiguration delays from nanoseconds to seconds.
2. CSIG's delay signal, and a sender that reacts to CSIG.
3. One file that describes a whole run: topology, transports, workload and failures. A format for the trace.

## Performance

1. A port with a single FIFO queue that needs no timer for a packet that waits. We estimate that this saves 33% of the time at such a port.
2. The target is 3x the time of the [floor](performance.md#the-floor), a program written by hand for one fabric. Today it is about 5x.
3. The candidates in [acceleration.md](acceleration.md#open-questions).

## Proofs

1. Every event is delivered once, in the order of `Sequential`.
2. Every packet that a port accepts is transmitted, dropped with a record, or still queued.

## Differences not traced

- DCTCP: the period of the queue oscillations is 7% to 8% from ns-3 with PRR at 2 and 40 flows.
- Ultra Ethernet: 2% to 6% more retransmissions than uet-htsim in the 15:1 incast.
- NDP: 2% to 3% fewer retransmissions than htsim at 10 Gb/s.
- CONGA and DRILL: at 70% load flows up to 100 kB take 7% to 17% longer than in ns-3 under CONGA and 14% to 16% less under DRILL.
- reTCP: without resizing it gains 25 points at 16 packets, where the testbed gains few. Vegas utilizes the circuit 28 points less than on the testbed.
- CUBIC: 1.4% to 2.4% below the function of RFC 9438. Square root law: 3% to 5% below the fits in its paper.
