# ns2-xpass-f4e38bc

The ns-2.35 of "Credit-Scheduled Delay-Bounded Congestion Control for Datacenters" (Cho, Jang and Han, SIGCOMM 2017), <https://github.com/kaist-ina/ns2-xpass/tree/f4e38bc>. Read on 2026-12-27: `scripts/large-scale-fattree.tcl`, `xpass/xpass.cc`, `queue/xpass-drop-tail.cc` and `tcl/lib/ns-default.tcl`.

| Preset | Value | Where it stands |
| --- | --- | --- |
| `PODS`, `CORES`, `AGGREGATIONS`, `TORS`, `HOSTS_PER_TOR` | 8 cores, 16 aggregation switches, 32 ToRs, 192 hosts | `large-scale-fattree.tcl` |
| `LINK` | 10 Gb/s, 4 µs | the same script: `linkRate`, `linkDelayAggrCore` |
| `queues(..)`, shaper | 84 of every 1,622 bytes, 64,734,895 bytes/s at 10 Gb/s, in bursts of 2 credits | `creditBW`, `maxCreditBurst` |
| `queues(..)`, sizes | 8 credits, 250 packets | `creditBuffer`, `dataBufferFromTorToHost` |
| `expresspass(..)`, packets | 1,460 bytes and 78, credits of 76 to 92, others of 84 | `maxEthernetSize`, `xpassHdrSize`, `minCreditSize`, `maxCreditSize`, `minEthernetSize` |
| `alpha`, `w_init` | 1/2, 1/16 | `alpha`, `w_init` |
| `alpha_packets` | 40 packets | `recv_credit_request` in `xpass.cc` |
| `w_min`, `w_max`, `w_step` | 0.01, 0.5, 0.05 | `min_w_` in the script, `credit_feedback_control` in `xpass.cc` |
| `target_loss` | 0.125 | `target_loss_scaling_` |
| `jitter`, `rto` | 0.1, 100 µs | `maxJitter`, `retransmit_timeout_` |

Sizes there count the preamble and the IFG, so `LINK` has neither. A host has a queue of 1,000 packets there.

The paper's Algorithm 1 has a fixed target loss of 10%, where the simulator's falls to 0 as a flow nears the rate of the link. In the paper `w` goes half the way to `w_max` in each RTT without loss, and here it grows by 0.05.
