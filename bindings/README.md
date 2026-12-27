# Bindings

Programs in C and C++ can use margay as their network. The bindings are not part of the published crate.

## C and C++

`c/` is a static library with the header [margay.h](c/margay.h). A program passes a topology and the name of a transport and starts flows. It gets a callback when a flow has arrived, when a flow is acknowledged, and when a timer expires. [example.c](c/example.c) sends a request and its response:

```console
$ cd bindings/c && cargo build --release
$ cc example.c target/release/libmargay_c.a -lpthread -ldl -lm -o example && ./example
answer after 22.404 us
```

A callback acts at the current time and for its own host only, because nothing crosses a network in zero time. `margay_run` returns -1 if flows are left unacknowledged, for example after a PFC deadlock, and `margay_error` says how many.

`c/tests/ring.rs` runs a ring all-reduce through this interface. Every member completes at the same picosecond as with margay's own `RingAllReduce`.

## ASTRA-sim

`astra-sim/` runs [ASTRA-sim](https://github.com/astra-sim/astra-sim) on margay. ASTRA-sim provides execution traces, collectives and compute, and margay carries the messages. The program takes the options and the topology files of ASTRA-sim's ns-3 frontend. `--transport` is one of `ue-1.1`, `rocev2`, `dcqcn`, `hpcc`, `timely` and `dctcp`.

```console
$ bindings/astra-sim/build.sh
$ bindings/astra-sim/run.sh all_reduce 8 bindings/astra-sim/8-hosts-400g.txt --transport=rocev2
      8 97928
```

The output says that 8 ranks completed after 97,928 ns. A run in which a rank does not complete fails. `build.sh` fetches ASTRA-sim at a fixed commit and needs a C++ compiler, CMake, protoc and the protobuf headers.

`ns-3.sh` runs the same case on ASTRA-sim's ns-3. The table compares collectives of 1 MB on the topology of its example, with 200 Gb/s links, 10 µs from host to host, no congestion control and no congestion.

| Collective | Ranks | ns-3 | margay | Steps | Difference per step |
| --- | --- | --- | --- | --- | --- |
| all-gather | 4 | 370,096 ns | 253,242 ns | 12 | 9,738 ns |
| all-gather | 8 | 863,504 ns | 590,846 ns | 28 | 9,738 ns |
| all-gather | 16 | 1,850,320 ns | 1,266,054 ns | 60 | 9,738 ns |
| reduce-scatter | 16 | 1,245,520 ns | 646,235 ns | 60 | 9,988 ns |
| all-reduce | 16 | 2,489,200 ns | 1,290,630 ns | 120 | 9,988 ns |
| all-to-all | 16 | 9,949,480 ns | 5,155,201 ns | 480 | 9,988 ns |

The difference is the 10 µs that an ACK takes. The ns-3 frontend notifies the receiver of a message when the sender has the last ACK, and margay when the last byte arrives. The all-gather has messages of 262,144 bytes and differs by 262 ns less, because a packet has 36 bytes of headers in that ns-3 and 48 in margay's RoCEv2, and ns-3 rounds its serialization delay of 41.44 ns down to 41.
