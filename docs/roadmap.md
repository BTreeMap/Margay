# Roadmap

Items are in order of work, without dates.

## Versions

0.1.0 is the version whose interfaces are meant to last: a study written against it builds against every 0.1. Before it every public trait, type and name is reviewed.

1.0 is the version to rely on. The bar is 30 to 50 reproduced papers and standards. [40 are done](../reproductions/README.md).

## Reproductions

1. InfiniFlow, SIGCOMM 2026: flow control by credits, for each class of a link and for all together. Its ns-3 code and its measurements on an FPGA would be the first reference for our CBFC.
2. EQDS, NSDI 2022, against htsim.
3. UCMP, SIGCOMM 2024: paths over circuits that depend on what a flow has sent. With it, short and bulk flows at the same time on Opera.
4. LinkGuardian, SIGCOMM 2023: the messages by which a link learns of a corrupted packet and sends it again. Our retry of the link layer has none.
5. NegotiaToR, SIGCOMM 2024, whose switches ask each other for optical circuits.
6. Collectives on fabrics of packet and circuit switches: MixNet, SIGCOMM 2025, and Opus, SIGCOMM 2026.

## Models

1. Several circuit switches side by side, and paths over more than one circuit. Then results for reconfiguration delays from nanoseconds to seconds.
2. CSIG's delay signal, and a sender that reacts to CSIG.
3. One file that describes a whole run: topology, transports, workload and failures. A format for the trace.

## Performance

1. The target is 2x the time of the [floor](performance.md#the-floor), a program written by hand for one fabric. Today it is 2.1x to 2.7x.
2. Hosts that touch less memory. With Ultra Ethernet a packet takes about 1.6x as long with 101,306 hosts as with 1,024, because the state of so many hosts does not fit the cache.
3. Runs on more than 2 cores, which we have not measured.
4. The candidates in [acceleration.md](acceleration.md#open-questions).

## Proofs

1. Every event is delivered once, in the order of `Sequential`.
2. Every packet that a port accepts is transmitted, dropped with a record, or still queued.

## Differences not traced

- Ultra Ethernet: 4% more retransmissions than uet-htsim in the 15:1 incast.
- NDP: 1% to 2% fewer retransmissions than htsim in a permutation at 10 Gb/s.
- CONGA: at 70% load flows up to 100 kB take 4% to 11% longer than in ns-3, with the same rules for load.
- Opera: at 10% load flows above 100 kB take 3% less on average than in opera-sim.
- MRC collectives: at 1% loss the all-to-all is up to 5.5x faster than on the testbed over RoCEv2, and up to 1.7x over MRC.
- reTCP: without resizing it gains 25 points at 16 packets, where the testbed gains few. Vegas and DCTCP utilize the circuit 19 and 7 points less than on the testbed.
- Reverie: under SONiC 18 of 4,128 answers over TCP take more than 2 ms, and 89 in ns-3.
- pFabric's probe mode: 50 flows of 20 MB to one host lose 2.5% of all bytes, and 6.3% in ns-2.
- Sizing router buffers: 3% fewer drops than in ns-2 with 100 flows and 64 packets, under the same rules for the window.
