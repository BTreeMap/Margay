# Bindings

margay is a Rust library. These two directories let other programs use it as their network. Neither is part of the published crate.

## C and C++

`c/` is a static library with the header [margay.h](c/margay.h). A program gives a topology and the name of a transport, and starts flows at hosts. It is called when a flow has arrived, when one is acknowledged, and when a timer it has set is due. [example.c](c/example.c) sends a request and its answer:

```console
$ cd bindings/c && cargo build --release
$ cc example.c target/release/libmargay_c.a -lpthread -ldl -lm -o example && ./example
answer after 22.404 us
```

What is asked for in a call happens at the time of the call and at its host. A call at one host cannot act for another, because nothing in a network reaches another host in no time. `margay_run` returns -1 if it ends with flows that were not acknowledged, as after a deadlock of PFC, and `margay_error` says how many.

`c/tests/ring.rs` drives a ring all-reduce through the interface. Every member ends at the picosecond at which margay's own `RingAllReduce` does.

## ASTRA-sim

`astra-sim/` runs [ASTRA-sim](https://github.com/astra-sim/astra-sim) with margay as its network. Execution traces, collectives and compute are ASTRA-sim's, and margay carries the messages. The program takes the options of ASTRA-sim's ns-3 frontend and the same topology files, and `--transport` names one of `ue-1.1`, `rocev2`, `dcqcn`, `hpcc`, `timely` and `dctcp`:

```console
$ bindings/astra-sim/build.sh
$ bindings/astra-sim/run.sh all_reduce 8 bindings/astra-sim/8-hosts-400g.txt --transport=rocev2
      8 97928
```

`build.sh` fetches ASTRA-sim at a fixed commit and needs a C++ compiler, CMake, protoc and the headers of protobuf. The output says that 8 ranks took 97,928 ns. A run in which a rank does not finish ends with an error.

`ns-3.sh` runs the same case on ASTRA-sim's ns-3. The table has its collectives of 1 MB on the topology of its example, with links of 200 Gb/s and 10 us from host to host. Neither has congestion control here (`rocev2`), and there is no congestion.

| Collective, ranks | ns-3 | margay | Steps | Difference per step | Time to run, ns-3 and margay |
| --- | --- | --- | --- | --- | --- |
| all-gather, 4 | 370,096 ns | 253,242 ns | 12 | 9,738 ns | 1.4 s, 0.02 s |
| all-gather, 8 | 863,504 ns | 590,846 ns | 28 | 9,738 ns | 2.5 s, 0.04 s |
| all-gather, 16 | 1,850,320 ns | 1,266,054 ns | 60 | 9,738 ns | 7.2 s, 0.09 s |
| reduce-scatter, 16 | 1,245,520 ns | 646,235 ns | 60 | 9,988 ns | 1.7 s, 0.02 s |
| all-reduce, 16 | 2,489,200 ns | 1,290,630 ns | 120 | 9,988 ns | 2.2 s, 0.03 s |
| all-to-all, 16 | 9,949,480 ns | 5,155,201 ns | 480 | 9,988 ns | 5.7 s, 0.06 s |

The ns-3 frontend tells the receiver of a message that it has arrived when the sender has the last ACK. Each step then takes the 10 us of that ACK longer than the message does. In margay a receiver learns of a message when its last byte arrives.

The 262 ns that are missing per step of the all-gather, whose messages have 262,144 bytes, come from how long a packet takes. It has 36 bytes of headers in that ns-3 and 48 in margay's RoCEv2, and ns-3 cuts 41.44 ns to 41.
