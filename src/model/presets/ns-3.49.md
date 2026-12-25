# ns-3.49

ns-3 at its release 3.49, commit `418210e8914e` of <https://github.com/nsnam/ns-3-dev-git/tree/ns-3.49>. Read on 2026-12-25: `src/internet/model/tcp-socket.cc`, `tcp-socket-base.cc`, `tcp-dctcp.cc`, `tcp-l4-protocol.cc` and `tcp-prr-recovery.cc`.

| Preset | Value | Where it stands |
| --- | --- | --- |
| `DCTCP.gain` | 4, a gain of 1/16 | `DctcpShiftG` is 0.0625 in `tcp-dctcp.cc` |
| `DCTCP.start` | 1,024, all | `DctcpAlphaOnInit` is 1.0 |
| `DCTCP.shrink` | `Spread` | `RecoveryType` is `TcpPrrRecovery` in `tcp-l4-protocol.cc`, and a socket does not grow its window while it reduces it |
| `DCTCP.least` | 1 | ns-3 has none: `TcpDctcp::GetSsThresh` sets no least window after a cut for marks. One segment is the least margay can say |
| `TCP.window` | 10 segments | `InitialCwnd` in `tcp-socket.cc` |
| `TCP.patience` | 1 s | `MinRto` in `tcp-socket-base.cc` |
| `TCP.delayed` | 200 ms | `DelAckTimeout`, with a `DelAckCount` of 2, in `tcp-socket.cc` |
| `TCP.segment`, `TCP.header` | 1,460 and 40 bytes | Not ns-3's. Its `SegmentSize` is 536 bytes by default, and every program we compared sets its own |

These presets put ns-3's numbers on margay's model. They do not make margay behave as ns-3: its receiver can leave a pair of segments unanswered until its timer when the mark changes between them, and margay's does not (docs/reproductions.md, under the two bottlenecks).
