# csg-htsim-841d9e7

htsim as Broadcom publishes it, <https://github.com/Broadcom/csg-htsim/tree/841d9e7>. Read on 2026-12-25: `sim/datacenter/main_ndp.cpp`, `sim/ndp.cpp` and `sim/cbrpacket.h`.

| Preset | Value | Where it stands |
| --- | --- | --- |
| `QUEUE` | 15 packets | `DEFAULT_QUEUE_SIZE` in `main_ndp.cpp` |
| `ndp(..).mss` | 9,000 bytes | `packet_size` in `main_ndp.cpp` |
| `ndp(..).header` | 64 bytes | `ACKSIZE` in `cbrpacket.h`, the size of a packet without its payload |
| `ndp(..).initial_window` | 15 packets | `cwnd` in `main_ndp.cpp` |
| `ndp(..).pull_interval` | a packet's time over 0.99 | `main_ndp.cpp` makes its pull pacers with a rate of 0.99 of the link |
| `ndp(..).class` | 1 | margay's: data in a class below headers and control, as htsim's queues serve headers first |

reproductions/ndp-2017 compares the two simulators with these numbers.
