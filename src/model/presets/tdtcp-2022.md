# tdtcp-2022

"[Time-division TCP for Reconfigurable Data Center Networks](https://doi.org/10.1145/3544216.3544254)" (Chen et al., SIGCOMM 2022). Read on 2026-12-26 in a [copy](https://par.nsf.gov/servlets/purl/10355894) that the U.S. National Science Foundation hosts, through a tool that answers questions about the page, and in the authors' code, [TDTCP](https://github.com/shuoshuc/TDTCP) at commit c68423d. It has the testbed, [etalon](https://github.com/ccanel/etalon) at commit b447bfe, and the sender, [linux-tdtcp](https://github.com/shuoshuc/linux-tdtcp) at commit c6d9570. The testbed runs [click-etalon](https://github.com/ccanel/click-etalon), read at commit fe261c0.

| Preset | Value | Where it stands |
| --- | --- | --- |
| `SLOTS` | 7 | Section 5.1, one configuration in seven is a circuit. `NUM_RACKS_FAKE` in `sigcomm22.py` |
| `DAY`, `NIGHT` | 180 µs, 20 µs | Section 5.1, `sigcomm22.py` |
| `HOSTS_PER_RACK` | 16 | Section 5.1 |
| `HOST_SPEED` | 40 Gb/s | Section 5.1, `DATA_RATE_Gbps_TDF` in `python_config.py` |
| `BOTH`, `BANDWIDTH`, `DELAY_FAST`, `DELAY_SLOW` | rates of a circuit and of the packet network, and the delay across a circuit and across each of the two links of the packet network | `bw-lat`, `bw-only`, `lat-only-fast` and `lat-only-slow` in `click_startup.sh` |
| `VOQ_PACKETS`, `RESIZED_VOQ_PACKETS`, `RESIZE_AHEAD` | 16 packets, and 50 from 150 µs before a circuit | Section 5.1, `sigcomm22.py` |
| `MARKING_THRESHOLD` | 10 packets | `DCTCP_THRESH` in `python_config.py` |
| `TCP` | as [`retcp-2020`](retcp-2020.md) | the same testbed, two years later |
