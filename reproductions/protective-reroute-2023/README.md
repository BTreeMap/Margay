# Protective ReRoute

With [Protective ReRoute](https://doi.org/10.1145/3603269.3604867) (Wetherall et al., SIGCOMM 2023) hosts go around a failure that routing has not repaired yet. At every retransmission timeout a TCP sender picks a new IPv6 flow label. Switches hash it for ECMP, so the connection takes another path at random. A receiver does the same for its ACKs when a segment comes as a duplicate, from the second one on. Google runs it on all its traffic, and Linux senders do it by default. Section 3 of the paper predicts with a simple model how fast connections recover. In margay, 20,000 TCP connections over 64 paths follow that model within 0.5 points at all times.

## Setup

Connections start at time 0, when some of the paths begin to drop everything. The first RTO of each is drawn from a lognormal distribution with σ = 0.6, and doubles with each timeout. A connection counts as failed once its segment is 2 s without an ACK, until it has one. These are the paper's choices. margay is `examples/protective_reroute_2023.rs`: 2 leaves, 64 spines, a host for every connection, and TCP with `protective_reroute`.

The paper has curves and few numbers. [model.py](model.py) is its model without a network, in 30 lines of Python: every segment and every ACK gets through with a fixed probability. We compare with that and with what the paper says about its curves.

## A fault of 40 s

Half of the paths drop everything in one direction for 40 s, as in Figure 4a. The table has the share of failed connections. margay has the range over 3 seeds, and the model 200,000 connections.

| Time | Median RTO of 1 s, model | margay | 0.5 s and σ = 0.06, model | margay | 0.1 s, model | margay |
| --- | --- | --- | --- | --- | --- | --- |
| 2 s | 24.8% | 24.7% to 25.1% | 0 | 0 | 4.0% | 3.8% to 4.1% |
| 5 s | 13.2% | 12.7% to 13.4% | 6.2% | 6.1% to 6.3% | 1.7% | 1.6% to 1.7% |
| 10 s | 7.4% | 7.2% to 7.6% | 3.1% | 3.0% to 3.2% | 0.9% | 0.8% to 0.9% |
| 20 s | 4.0% | 3.8% to 4.1% | 1.6% | 1.5% to 1.6% | 0.4% | 0.4% to 0.5% |
| 39 s | 2.2% | 2.0% to 2.1% | 0.8% | 0.7% to 0.8% | 0.2% | 0.2% to 0.3% |
| 60 s | 0.7% | 0.6% to 0.7% | 0.7% | 0.6% to 0.7% | 0.1% | 0.0% to 0.1% |
| 80 s | 0.04% | 0.03% to 0.07% | 0 | 0 | 0 | 0 |

This agrees with 3 statements of the paper:

- The failed share begins near 20%, far below the 50% that lose their first segment, because many connections have another path before the 2 s are over.
- With small RTOs more than 95% of the connections recover within seconds from a fault of up to half the paths.
- The fault ends after 40 s, but some connections wait until 80 s, because their RTO has grown that long.

## Faults that last

The median RTO is 1 s, as in Figures 4b and 4c.

| Time | 50% one way, model | margay | 25% one way, model | margay | 25% each way, model | margay | 50% each way, model | margay |
| --- | --- | --- | --- | --- | --- | --- | --- | --- |
| 2 s | 24.8% | 24.7% to 25.1% | 7.4% | 6.9% to 7.4% | 28.5% | 28.0% to 28.2% | 61.5% | 61.5% to 61.7% |
| 5 s | 13.1% | 12.7% to 13.4% | 2.2% | 2.1% to 2.2% | 18.1% | 17.7% to 17.9% | 52.3% | 52.1% to 52.4% |
| 10 s | 7.4% | 7.2% to 7.6% | 0.7% | 0.7% | 11.2% | 11.0% to 11.1% | 45.0% | 44.6% to 45.1% |
| 20 s | 4.0% | 3.8% to 4.1% | 0.2% | 0.2% | 6.4% | 6.1% to 6.3% | 37.6% | 37.3% to 37.8% |
| 39 s | 2.1% | 2.0% to 2.1% | 0.1% | 0.1% | 3.3% | 3.2% to 3.3% | 30.9% | 30.8% to 31.3% |
| 80 s | 1.1% | 1.0% | 0.0% | 0.0% | 1.6% | 1.6% to 1.7% | 24.5% | 24.5% to 24.7% |

The paper derives that the failed share falls as 1/t if half the paths fail and as 1/t² if a quarter do. From 5 to 20 s that is a factor of 4 and of 16. In margay it is 3.3 to 3.4 and 9 to 11, as in the model, because connections with a long first RTO make the tail heavier.

A quarter of the paths each way fails nearly as many connections as half of them one way, although 9 of 16 pairs of paths work. The paper gives the reason: a sender cannot know that only the ACKs are lost, so it leaves a good path, and the receiver waits for the second duplicate before it moves.

## Differences

- Linux moves the ACKs already with the first duplicate if its flow label is new (`tcp_rcv_spurious_retrans`). margay waits for the second, as the paper does.
- The paper's outage measurements on Google's backbones cannot be repeated.

## How to run

```console
$ cargo run --release --features mimalloc --example protective_reroute_2023 -- rto=1000 jitter=0
$ cargo run --release --features mimalloc --example protective_reroute_2023 -- rto=500 spread=6
$ cargo run --release --features mimalloc --example protective_reroute_2023 -- forward=25 reverse=25 rto=1000 jitter=0 until=1000
$ reproductions/protective-reroute-2023/model.py rto=1000 jitter=0
```
