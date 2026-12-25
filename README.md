# margay

A packet-level network simulator in Rust. A run is a function of its inputs: the same inputs give the same events in the same order.

The kernel is written: it orders events and delivers them to nodes. The network models (ports, switches, transports) are not, so margay cannot simulate a network yet. The [design](https://github.com/BTreeMap/Margay/blob/main/docs/design.md) says what is being built and why, and the [roadmap](https://github.com/BTreeMap/Margay/blob/main/docs/roadmap.md) gives the order.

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

## What the kernel does

- It delivers each node's events in order of time, then of source: input events, the node's own timers, then its incoming edges by number. No tie is left to the order of scheduling.
- It checks every send: the edge exists, the delay is at least the edge's minimum, and no message overtakes another on its edge. A broken rule stops the run and names the node and the time.
- It hashes the events each node receives into a digest. CI gets one digest on x86-64 and on ARM64, in debug and in release builds.
- It costs 41 to 74 ns per event with 1,000 nodes and 183 to 193 ns with 100,000, at up to a million pending events, on two shared cores of a cloud machine. [Performance](https://github.com/BTreeMap/Margay/blob/main/docs/performance.md) has the method.

## Not there yet

- Network models. The first are an Ethernet port, a switch, and the Ultra Ethernet transport.
- Proofs. The kernel is written to be proved with Verus, and nothing is proved today.
- More than one thread.

## License

MIT
