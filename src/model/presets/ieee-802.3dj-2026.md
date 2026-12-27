# ieee-802.3dj-2026

IEEE Std 802.3, Ethernet, with its amendment 802.3dj-2026. The standard itself was not opened. Read on 2026-12-25: a report of the amendment's approval at <https://techblog.comsoc.org/2026/12/12/what-the-ieee-802-3dj-standard-and-1-6tbe-mean-for-high-speed-lans-and-infiniband/>, and the packet's layout at <https://en.wikipedia.org/wiki/Ethernet_frame>, which cites the standard's section 4.2.5.

| Preset | Value | Where it stands |
| --- | --- | --- |
| `SPEEDS` | 1 Gb/s to 1.6 Tb/s | The report: 802.3dj adds 1.6 Tb/s. The speeds below it are older amendments, listed from memory and not read anywhere on that day |
| `ethernet(..).preamble` | 8 bytes | The frame's layout: a preamble of 7 bytes and a start delimiter of 1 |
| `ethernet(..).ifg` | 12 bytes | The frame's layout: 12 idle bytes between packets |
| `ethernet(..).speed` | 8,000 ps over the speed in Gb/s | Arithmetic. A real link also spends bits on its coding and on error correction, which margay does not count |

[usage.md](../../../docs/usage.md#typical-hardware) has the reach of cables.
