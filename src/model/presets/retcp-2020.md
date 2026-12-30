# retcp-2020

"[Adapting TCP for Reconfigurable Datacenter Networks](https://www.usenix.org/conference/nsdi20/presentation/mukerjee)" (Mukerjee et al., NSDI 2020). Read on 2026-12-26 in two copies that its authors host ([one](https://mattmukerjee.com/papers/nsdi20-paper-mukerjee.pdf), [two](https://cseweb.ucsd.edu//~snoeren/papers/etalon-nsdi2020.pdf)), through a tool that answers questions about the page, and in the authors' code, [etalon](https://github.com/mukerjee/etalon) at commit 750ef82.

| Preset | Value | Where it stands |
| --- | --- | --- |
| `RACKS` | 25 | Section 4, a week of 4,800 µs. `NUM_RACKS_FAKE` in `nsdi2020_graphs.py` |
| `HOSTS_PER_RACK` | 16 | Section 4 |
| `HOST_SPEED` | 40 Gb/s | `DATA_RATE_Gbps_TDF` in `python_config.py`, the rate that `common.py` gives to `netem` for each host. Section 4.4 has 10 Gb/s |
| `PACKET_SPEED`, `PACKET_DELAY` | 10 Gb/s, 5 µs for each of two links | Section 4, `PACKET_BW_Gbps` and `PACKET_LATENCY_us` in `python_config.py` |
| `CIRCUIT_SPEED`, `CIRCUIT_DELAY` | 80 Gb/s, 30 µs | Section 4, `CIRCUIT_BW_Gbps` and `CIRCUIT_LATENCY_us` |
| `DAY`, `NIGHT` | 180 µs, 20 µs | Section 4, `nsdi2020.py` |
| `VOQ_PACKETS`, `RESIZED_VOQ_PACKETS` | 16 and 50 packets | Section 5.2, `SMALL_QUEUE_CAP` and `BIG_QUEUE_CAP` in `nsdi2020.py` |
| `MARKING_THRESHOLDS` | 10 and 31 packets | Section 6.2 |
| `TCP` | 9,000-byte packets | Section 4. `DEFAULT_REQUEST_SIZE` is 8,948 bytes of payload |
| `TCP` | every segment acknowledged at once | margay's choice: the application writes one segment at a time, and Linux acknowledges the end of a write as soon as it is read |
| `TCP` | an RTO of 10 ms at least | margay's reading: the testbed runs 20 times slower than the network it stands for, and the kernel's timers do not slow down with it, so Linux's 200 ms are 10 ms here. `timer_margin` is `TCP_TIMEOUT_MIN` for the same reason: 2 jiffies are 8 ms in Ubuntu's kernel 4.15 (`bin/kernel_install.sh`), and 0.4 ms here |
