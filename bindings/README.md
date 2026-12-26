# Bindings

margay is a Rust library. These two directories let other programs use it as their network. Neither is part of the published crate.

## C and C++

`c/` is a static library with the header [margay.h](c/margay.h). A program gives a topology and the name of a transport, and starts flows at hosts. It is called when a flow has arrived, when one is acknowledged, and when a timer it has set is due. [example.c](c/example.c) sends a request and its answer:

```console
$ cd bindings/c && cargo build --release
$ cc example.c target/release/libmargay_c.a -lpthread -ldl -lm -o example && ./example
answer after 22.404 us
```

What is asked for in a call happens at the time of the call and at its host. A call at one host cannot act for another, because nothing in a network reaches another host in no time.

`c/tests/ring.rs` drives a ring all-reduce through the interface. Every member ends at the picosecond at which margay's own `RingAllReduce` does.
