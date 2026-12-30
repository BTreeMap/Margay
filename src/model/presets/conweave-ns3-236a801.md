# conweave-ns3-236a801

The ns-3 of "Network Load Balancing with In-network Reordering Support for RDMA" (Song et al., SIGCOMM 2023), made from that of `hpcc-2019`, <https://github.com/conweave-project/conweave-ns3/tree/236a801>. Read on 2026-12-27: `run.py`, `scratch/network-load-balance.cc`, `config/leaf_spine_128_100G_OS2.txt`, `traffic_gen/AliStorage2019.txt`, and `rdma-hw.cc`, `rdma-queue-pair.cc`, `rdma-queue-pair.h`, `switch-mmu.cc`, `switch-node.cc`, `conweave-routing.cc`, `conweave-voq.cc`, `conga-routing.cc` and `letflow-routing.cc` in `src/point-to-point/model`.

| Preset | Value | Where it stands |
| --- | --- | --- |
| `FABRIC` | 8 leaves, 8 spines, 16 hosts at a leaf | `leaf_spine_128_100G_OS2.txt` |
| `LINK` | 100 Gb/s, 1 µs | the same file |
| `ROCE` | packets of 1,000 bytes and 48, ACKs of 60 ahead of data | `PACKET_PAYLOAD_SIZE`, and `AckHighPrio` in `network-load-balance.cc` |
| `ROCE`, `nack_interval` and `rto` | 4 µs and 4 ms | `NACKGenerationInterval` and `L2Timeout` in `rdma-hw.cc` |
| `ROCE`, `cnp_with_nack` | every NACK is also a CNP | `ReceiveUdp` there |
| `IRN`, `bdp_cap` | 104 packets | `topo2bdpMap` in `network-load-balance.cc`: 104,000 bytes |
| `IRN`, `rto_low_packets` | 4 packets | `GetRto` in `rdma-queue-pair.h`: 3 without the last one sent |
| `IRN`, `rto_low` and `rto` | 100 and 320 µs | `IrnRtoLow` and `IrnRtoHigh` in `network-load-balance.cc` |
| `DCQCN` | steps of 40 and 100 Mb/s, and the rest as `hpcc-2019` | `run.py` |
| `MARKING` | 100 kB, 400 kB and 20% | `run.py` |
| `lossy(..)` | a queue takes as much as is free | `EgressAlpha` in `switch-mmu.cc`. 8 packets are set aside for each port |
| `lossless(..)` | a pause at 1/16 of what is free | `IngressAlpha` there. Another 27,096 bytes are set aside for each port, its headroom |
| `CONWEAVE`, `reply` | 8 µs | 4 µs there and back, and `cwh_extra_reply_deadline` in `run.py` |
| `CONWEAVE`, `path_busy` | 16 µs | `cwh_path_pause_time` in `run.py`. The paper has 8 µs |
| `CONWEAVE`, `inactive`, `resume_extra` and `resume_default` | 300, 16 and 200 µs | `run.py`, for a leaf-spine network |
| `CONWEAVE`, `control_class` and `control_size` | ahead of data, 64 bytes | `SendReply` in `conweave-routing.cc`: with the priority of ACKs |
| `CONGA` | 50 µs, 0.2, 3 bits and 500 µs | `network-load-balance.cc` |
| `FLOWLET_GAP` | 100 µs, of CONGA and LetFlow | the same file |
| `ALI_STORAGE` | flows of up to 2 MB, 69% of them up to 8 kB | `AliStorage2019.txt` |

A leaf has 24 ports and a spine 8, so a spine there has more to share. margay gives both the buffer of a leaf.
