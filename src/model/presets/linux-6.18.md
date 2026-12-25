# linux-6.18

The Linux kernel at its tag v6.18, <https://github.com/torvalds/linux/tree/v6.18>. Read on 2026-12-25: `include/net/tcp.h`, `net/ipv4/tcp_cong.c`, `net/ipv4/tcp_dctcp.c` and `net/ipv4/tcp_input.c`.

| Preset | Value | Where it stands |
| --- | --- | --- |
| `DCTCP.gain` | 4, a gain of 1/16 | `dctcp_shift_g` in `tcp_dctcp.c` |
| `DCTCP.start` | 1,024, all | `dctcp_alpha_on_init` is `DCTCP_MAX_ALPHA` |
| `DCTCP.shrink` | `Spread` | `tcp_cwnd_reduction` brings the window down as acknowledgements come, and `tcp_cong_control` does not grow it meanwhile (`tcp_input.c`). A reduction ends when something sent after its start is acknowledged |
| `DCTCP.least` | 2 | `dctcp_ssthresh` |
| `TCP.window` | 10 segments | `TCP_INIT_CWND` in `tcp.h` |
| `TCP.patience` | 200 ms | `TCP_RTO_MIN` is HZ/5. Linux's first timeout is 1 s (`TCP_TIMEOUT_INIT`), and margay has one number for both |
| `TCP.delayed` | 40 ms | `TCP_DELACK_MIN` is HZ/25. Linux's wait moves between that and 200 ms (`TCP_DELACK_MAX`) and it answers at once in some states. margay holds a lone segment for one fixed time |
| `TCP.abc` | no limit | `tcp_slow_start` and `tcp_cong_avoid_ai` in `tcp_cong.c` grow a window by the packets an acknowledgement covers, however many |
| `TCP.growth` | `Stepped`, the count starting again at a cut | `tcp_cong_avoid_ai` adds a packet once `snd_cwnd_cnt` reaches the window, and `tcp_init_cwnd_reduction` and `tcp_enter_loss` set that count to 0 (`tcp_input.c`) |
| `TCP.segment`, `TCP.header` | 1,460 and 40 bytes | Not Linux's: margay's frame of 1,500 bytes |

`Shrink::Spread` is written from `tcp_cwnd_reduction` in bytes, where Linux counts packets. Linux has selective acknowledgements and more that margay's TCP does not model. No preset here was compared with a run of Linux.
