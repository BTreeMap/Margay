# dctcp-2010

Alizadeh, Greenberg, Maltz, Padhye, Patel, Prabhakar, Sengupta and Sridharan, "Data Center TCP (DCTCP)", SIGCOMM 2010, <https://doi.org/10.1145/1851275.1851192>. Read on 2026-12-25 from the [copy of its first author](https://people.csail.mit.edu/alizadeh/papers/dctcp-sigcomm10.pdf).

| Preset | Value | Where it stands |
| --- | --- | --- |
| `DCTCP.shift_g` | 4, a gain of 1/16 | Section 3.5: g is 1/16 in all experiments |
| `DCTCP.initial_alpha` | 0 | Not in the paper, which gives the estimate no first value. margay's choice. Linux starts from all |
| `DCTCP.reduction` | `Immediate` | Section 3.1: the window times 1 − α/2, at most once a window of data (footnote 4). Nothing is said of holding it or of bringing it down over a round trip |
| `DCTCP.min_cwnd` | 1 | Not in the paper, which gives no minimum window. margay's choice. With receivers that ACK every second packet a sender needs 2 |
| `MARKING_1G` | above 20 packets | Section 3.5. A packet is marked by the queue it finds as it arrives (Section 3.1) |
| `MARKING_10G` | above 65 packets | Section 3.5 |
| `MIN_RTO` | 10 ms | Sections 4.2 and 4.3 set RTOmin to 10 ms. Section 2.3.2 gives 300 ms for production |

The paper's receivers acknowledge every second packet (Section 3.1, footnote 3) and give no time after which a lone packet is acknowledged. `tcp::Config::delayed_ack` takes that time. The paper does not say how a window grows when one acknowledgement covers two packets. Where margay's receivers acknowledge every second packet in its reproduction, an acknowledgement counts for two (`abc_limit` of `Reno`), which is margay's choice.
