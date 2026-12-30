# pfabric-2013

Alizadeh, Yang, Sharif, Katti, McKeown, Prabhakar and Shenker, "pFabric: Minimal Near-Optimal Datacenter Transport", SIGCOMM 2013, <https://people.csail.mit.edu/alizadeh/papers/pfabric-sigcomm13.pdf>. Its ns-2 code is `pFabric.patch` in the repository of PIAS, <https://github.com/HKUST-SING/PIAS-NS2/tree/5fb5867>. Read on 2026-12-25 to 2026-12-27.

| Preset | Value | Where it stands |
| --- | --- | --- |
| `FABRIC` | 9 leaves, 4 spines, 16 hosts a leaf | Section 5.1: 144 hosts under 9 leaf switches and 4 spine switches |
| `FABRIC`, `host_link` and `fabric_link` | 10 and 40 Gb/s | Section 5.1 |
| their `delay`, and `HOST_DELAY` | 0.2 µs a cable and 2.5 µs at a host | Section 5.1 gives an RTT of 14.6 µs over the spine and 13.3 µs below a leaf, of which 10 µs are spent in the hosts. margay's division: 14.8 and 13.3 µs for a full packet and its ACK |
| `QUEUE` | 36 kB, served and dropped by rank | Table 1, and Section 4.1 |
| `PFABRIC` | a first window of 12 packets, an RTO of 45 µs, SACK, no fast retransmit, probe mode after 5 timeouts in a row | Table 1, and Section 4.2. The published code never reads the option for probe mode, `prob_cap_` |
| `PFABRIC.receive_window` | 23 packets | `maxcwnd_` in `scripts/spine_empirical.tcl` of that repository: 1 less than a queue holds. The paper gives no limit, and with none slow start outgrows the queue of the sender's own port |
| `RENO` | in congestion avoidance a packet once as many ACKs have come as cwnd has packets, a part of a packet counted as one | `windowOption_ 0` in the scripts, and `TcpAgent::opencwnd` |
| `DCTCP_QUEUE` | 225 kB, marks above 22.5 kB | Table 1 |
| `TCP_DCTCP` | a first window of 12 packets, an RTO of 200 µs, no fast retransmit | Table 1. Section 5.2: all schemes run with packet spraying, and the best results come "after fast retransmissions are disabled" |
| `DCTCP.receive_window` and `.dctcp` | 149 packets, g of 1/16, α of 60/1,024 at first, and cwnd grows with every ACK but the first of those with an echo | `maxcwnd_` and `DCTCP_g` in the scripts. `ecn_burst_` in `tcp-full.cc` |
| `TCP_DCTCP`, `initial_alpha` | 60/1,024 | What a connection has after its handshake and a first flow of 5 packets: `update_ecnhat_alpha` in `tcp.cc` counts the ECE of the SYN ACK as a mark |
| `WEB_SEARCH`, `DATA_MINING` | | Figure 4 shows them. The points are those of `py/CDF_dctcp.txt` and `py/CDF_datamining.txt` of [YAPS](https://github.com/NetSys/simulator/tree/179b64ef), the simulator of the pHost paper (Gao et al., CoNEXT 2015), in packets of 1,460 bytes. The last point of data mining is a flow of 1 GB |
