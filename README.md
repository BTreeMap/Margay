# margay

A packet-level network simulator in Rust. A run is a function of its inputs: the same inputs give the same events in the same order.

The kernel is written: it orders events and delivers them to nodes. So are the first models: Ethernet ports with queues, switches, hosts, a fat tree, and NDP as the first real transport. On the same flows margay's NDP and htsim's agree to 0.5% on completion times, and margay takes a seventh to a quarter of the time ([reproductions](https://github.com/BTreeMap/Margay/blob/main/docs/reproductions.md)). The Ultra Ethernet transport is not written. The [design](https://github.com/BTreeMap/Margay/blob/main/docs/design.md) says what is being built and why, and the [roadmap](https://github.com/BTreeMap/Margay/blob/main/docs/roadmap.md) gives the order.

## Example

A node is a piece of state with a handler. The kernel gives it one event at a time, and the handler answers with sends, timers and trace records. Here two nodes pass a ball over 2 m of cable.

```rust
use margay::kernel::{Duration, Inputs, Node, Outbox, Outgoing, Sequential, Source, Time};
use std::error::Error;

const CABLE: Duration = Duration::from_ns(10);

struct Player {
    passes_left: u32,
}

impl Node for Player {
    type Message = ();
    type Record = u32;

    fn handle(&mut self, _: Time, _: Source, ball: (), out: &mut Outbox<(), u32>) {
        let left = self.passes_left;
        out.record(|| left);
        if left > 0 {
            self.passes_left -= 1;
            out.send(Outgoing(0), CABLE, ball);
        }
    }
}

fn main() -> Result<(), Box<dyn Error>> {
    let mut inputs = Inputs::new();
    let a = inputs.node(Player { passes_left: 2 })?;
    let b = inputs.node(Player { passes_left: 1 })?;
    inputs.edge(a, b, CABLE)?;
    inputs.edge(b, a, CABLE)?;
    inputs.event(Time::ZERO, a, ())?;

    let mut run = Sequential::with_digest(inputs);
    let mut trace = Vec::new();
    run.run(Time::MAX, &mut trace)?;
    for (time, node, left) in trace {
        println!("{time}: node {} has the ball, {left} passes left", node.0);
    }
    println!("digest {}", run.digest().expect("the run hashes"));
    Ok(())
}
```

```console
$ cargo run --example ball
0 ps: node 0 has the ball, 2 passes left
10000 ps: node 1 has the ball, 1 passes left
20000 ps: node 0 has the ball, 1 passes left
30000 ps: node 1 has the ball, 0 passes left
digest 4d0056e7f55d3846
```

## What works

- The kernel delivers each node's events in order of time, then of source: input events, the node's own timers, then its incoming edges by number. No tie is left to the order of scheduling.
- It checks every send: the edge exists, the delay is at least the edge's minimum, and no message overtakes another on its edge. A broken rule stops the run and names the node and the time.
- It hashes the events each node receives into a digest. CI gets one digest on x86-64 and on ARM64, in debug and in release builds.
- A port queues frames by class, marks them for congestion as they leave, and cuts a frame that does not fit to its headers if the frame allows it. A switch spreads frames over the shortest paths by a hash. Tests check these against arithmetic done by hand, to the picosecond.
- A frame costs 123 ns per link in a network of 256 hosts and 472 ns in one of 8,192, on one shared core of a cloud machine. [Performance](https://github.com/BTreeMap/Margay/blob/main/docs/performance.md) has the method.

## Not there yet

- The Ultra Ethernet transport, and the other transports people compare against.
- Enough reproduced results to rely on it: the [roadmap](https://github.com/BTreeMap/Margay/blob/main/docs/roadmap.md) asks for 30 to 50 papers, and one is done.
- Proofs. The kernel is written to be proved with Verus, and nothing is proved today.
- More than one thread.

## License

MIT
