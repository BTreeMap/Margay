# pfabric-2013

Alizadeh, Yang, Sharif, Katti, McKeown, Prabhakar and Shenker, "pFabric: Minimal Near-Optimal Datacenter Transport", SIGCOMM 2013, <https://people.csail.mit.edu/alizadeh/papers/pfabric-sigcomm13.pdf>. Read on 2026-12-25 and 2026-12-26.

| Preset | Value | Where it stands |
| --- | --- | --- |
| `SHAPE` | 9 leaves, 4 spines, 16 hosts a leaf | Section 5.1: 144 hosts under 9 leaf switches and 4 spine switches |
| `SPEEDS` | 10 and 40 Gb/s | Section 5.1 |
| `DELAYS` | 0.2 µs a cable and 2.5 µs at a host | Section 5.1 gives an RTT of 14.6 µs over the spine and 13.3 µs below a leaf, of which 10 µs are spent in the hosts. margay's division: 14.8 and 13.3 µs for a full packet and its ACK |
| `QUEUE` | 36 kB, served and dropped by rank | Table 1, and Section 4.1 |
| `PFABRIC` | a first window of 12 packets, an RTO of 45 µs, SACK, no fast retransmit | Table 1, and Section 4.2. The probe mode after five timeouts in a row is not written |
| `PFABRIC.receive_window` | 15 packets | `max_cwnd` in `py/run_experiments.py` of YAPS, below. The paper gives no limit, and with none slow start outgrows the queue of the sender's own port |
| `DCTCP_QUEUE` | 225 kB, marks above 22.5 kB | Table 1 |
| `DCTCP` | a first window of 12 packets, an RTO of 200 µs at least, no fast retransmit | Table 1. Section 5.2: all schemes run with packet spraying, and the best results come "after fast retransmissions are disabled". g of 1/16, α of 1 at first and one reduction a window are margay's choice |
| `WEB_SEARCH`, `DATA_MINING` | | Figure 4 shows them. The points are those of `py/CDF_dctcp.txt` and `py/CDF_datamining.txt` of [YAPS](https://github.com/NetSys/simulator/tree/179b64ef), the simulator of the pHost paper (Gao et al., CoNEXT 2015), in packets of 1,460 bytes. The last point of data mining is a flow of 1 GB |
