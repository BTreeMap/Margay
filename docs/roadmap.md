# Roadmap

Items are in order of work, without dates.

## Versions

0.1.0 is the version whose interfaces are meant to last: a study written against it builds against every 0.1. Before it every public trait, type and name is reviewed.

1.0 is the version to rely on. The bar is 30 to 50 reproduced papers and standards. [40 are done](../reproductions/README.md).

## Reproductions

1. EQDS, NSDI 2022.
2. Short and bulk flows at the same time on Opera.
3. NegotiaToR, SIGCOMM 2024, whose switches ask each other for optical circuits.

## Models

1. Several circuit switches side by side, and paths over more than one circuit. Then results for reconfiguration delays from nanoseconds to seconds.
2. CSIG's delay signal, and a sender that reacts to CSIG.
3. One file that describes a whole run: topology, transports, workload and failures. A format for the trace.

## Performance

1. The target is 2x the time of the [floor](performance.md#the-floor), a program written by hand for one fabric. Today it is 2.3x to 2.8x.
2. A port with a single FIFO queue that computes when a packet leaves as the packet arrives, and does not queue it. We estimate that this saves 15% of the instructions of a packet-hop.
3. Runs on more than 2 cores, which we have not measured.
4. The candidates in [acceleration.md](acceleration.md#open-questions).

## Proofs

1. Every event is delivered once, in the order of `Sequential`.
2. Every packet that a port accepts is transmitted, dropped with a record, or still queued.

## Differences not traced

- DCTCP: the period of the queue oscillations is 7% to 8% from ns-3 with PRR at 2 and 40 flows.
- Ultra Ethernet: 2% to 6% more retransmissions than uet-htsim in the 15:1 incast.
- NDP: 2% to 3% fewer retransmissions than htsim at 10 Gb/s.
- DRILL: flows up to 100 kB take 6% to 16% less than in ns-3.
- MRC collectives: at 1% loss the all-to-all is up to 5x faster than on the testbed over RoCEv2, and up to 1.7x over MRC.
- reTCP: without resizing it gains 25 points at 16 packets, where the testbed gains few. Vegas utilizes the circuit 28 points less than on the testbed.
- CUBIC: 1.4% to 2.4% below the function of RFC 9438. Square root law: 3% to 5% below the fits in its paper.
