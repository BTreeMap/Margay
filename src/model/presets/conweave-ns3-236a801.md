# conweave-ns3-236a801

The ns-3 of "Network Load Balancing with In-network Reordering Support for RDMA" (Song et al., SIGCOMM 2023), made from that of `hpcc-2019`, <https://github.com/conweave-project/conweave-ns3/tree/236a801>. Read on 2026-12-27: `run.py`, `scratch/network-load-balance.cc`, `config/leaf_spine_128_100G_OS2.txt`, and `rdma-hw.cc`, `rdma-queue-pair.cc`, `rdma-queue-pair.h`, `switch-mmu.cc` and `switch-node.cc` in `src/point-to-point/model`.

| Preset | Value | Where it stands |
| --- | --- | --- |
| `SHAPE` | 8 leaves, 8 spines, 16 hosts at a leaf | `leaf_spine_128_100G_OS2.txt` |
| `LINK` | 100 Gb/s, 1 µs | the same file |
| `ROCE` | packets of 1,000 bytes and 48, ACKs of 60 ahead of data | `PACKET_PAYLOAD_SIZE`, and `AckHighPrio` in `network-load-balance.cc` |
| `IRN`, `cap` | 104 packets | `topo2bdpMap` in `network-load-balance.cc`: 104,000 bytes |
| `IRN`, `few` | 4 packets | `GetRto` in `rdma-queue-pair.h`: 3 without the last one sent |
| `IRN`, `rto_low` and `rto` | 100 and 320 µs | `IrnRtoLow` and `IrnRtoHigh` in `network-load-balance.cc` |
| `lossy(..)` | a queue takes as much as is free | `EgressAlpha` in `switch-mmu.cc`. 8 packets are set aside for each port |
| `lossless(..)` | a pause at 1/16 of what is free | `IngressAlpha` there. Another 27,096 bytes are set aside for each port, its headroom |

A leaf has 24 ports and a spine 8, so a spine there has more to share. margay gives both the buffer of a leaf.
