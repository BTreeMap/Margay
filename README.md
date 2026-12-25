# margay

A packet-level network simulator in Rust. A run is a function of its inputs: the same inputs give the same events in the same order.

The kernel is written: it orders events and delivers them to nodes, on one thread or on several with the same result. So are the first models: Ethernet ports with queues, switches, optical circuit switches, hosts, a fat tree, and two transports, NDP and TCP with DCTCP. On the same flows margay's NDP and htsim's agree to 0.5% on completion times, and margay takes a seventh to a quarter of the time. The queue of margay's DCTCP peaks within one packet of the analysis in the DCTCP paper and within three of ns-3.49, which takes 45 to 56 times as long for the same simulated second. Over two bottlenecks its senders get the throughputs the paper measured on a testbed to within 2.6% when they keep two segments in their window, where ns-3's own example for that figure gives one group less than half. A flow over a line that loses one packet in 10,000 follows the square root law of Mathis et al., 1.3% to 2.3% below the constants they derive. Hundreds of flows behind a small buffer use a line as ns-2.35 says they do, to 0.6 points in the 16 rows of the table of Appenzeller et al. ([reproductions](https://github.com/BTreeMap/Margay/blob/main/docs/reproductions.md)). An optical circuit switch passes a frame while its circuit is lit, with routes that stay as they began. The Ultra Ethernet transport is not written. The [design](https://github.com/BTreeMap/Margay/blob/main/docs/design.md) says what is being built and why, and the [roadmap](https://github.com/BTreeMap/Margay/blob/main/docs/roadmap.md) gives the order.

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

    let mut run = Sequential::with_checksum(inputs);
    let mut trace = Vec::new();
    run.run(Time::MAX, &mut trace)?;
    for (time, node, left) in trace {
        println!("{time}: node {} has the ball, {left} passes left", node.0);
    }
    println!("checksum {}", run.checksum().expect("the run hashes"));
    Ok(())
}
```

```console
$ cargo run --example ball
0 ps: node 0 has the ball, 2 passes left
10000 ps: node 1 has the ball, 1 passes left
20000 ps: node 0 has the ball, 1 passes left
30000 ps: node 1 has the ball, 0 passes left
checksum 52faa963902e1c33
```

## What works

- The kernel delivers each node's events in order of time, then of source: input events, the node's own timers, then its incoming edges by number. No tie is left to the order of scheduling.
- It checks every send: the edge exists, the delay is at least the edge's minimum, and no message overtakes another on its edge. A broken rule stops the run and names the node and the time.
- It hashes the events each node receives into a checksum. CI gets one checksum on x86-64 and on ARM64, in debug and in release builds.
- `Parallel` divides the nodes into parts by the delays between them and runs the parts on several threads. Every test compares its events and its trace with those of `Sequential`.
- A port queues frames by class, marks them for congestion as they arrive or as they leave, and cuts a frame that does not fit to its headers if the frame allows it. A line can lose frames, every nth or by chance, one way or both. A switch spreads frames over the shortest paths by a hash, and waits for a whole frame or cuts through. Tests check these against arithmetic done by hand, to the picosecond.
- A link goes down at a moment given before the run, until another, and its port holds the frames it is given meanwhile or drops them. An optical circuit switch joins its ports in pairs and changes the pairs on a schedule. A new circuit is dark while the switch moves the light and the far receiver locks, and a frame is lost unless its circuit is lit from its first bit to its last. Tests check both against arithmetic, a port on 200 random schedules ([design](https://github.com/BTreeMap/Margay/blob/main/docs/design.md#optical-circuit-switches)).
- Numbers read from papers, kernels, standards and chips are presets. Each is named for its source, `dctcp-2010` or `linux-6.18`, and has a file that says where every number stands ([presets](https://github.com/BTreeMap/Margay/tree/main/src/model/presets)).
- Links and switches can be those of hardware in production at the end of 2026 ([hardware](https://github.com/BTreeMap/Margay/blob/main/docs/hardware.md)).
- Flows come from three published size distributions as a Poisson process, the same on every machine, onto a fat tree or a network of leaves and spines ([workloads](https://github.com/BTreeMap/Margay/blob/main/docs/workloads.md)).
- TCP is NewReno with the retransmission timer of RFC 6298, and DCTCP on top, with the rules of the DCTCP paper, of Linux or of ns-3, and receivers that answer every packet or every second one. Tests check its window growth and its recovery from loss against arithmetic done by hand.
- In a network of 8,192 hosts a frame costs 341 ns per link on `Sequential` and 110 ns on `Parallel` with two threads, on a cloud machine with two cores. On a fat tree of 432 hosts the gain is 1.3 times. [Performance](https://github.com/BTreeMap/Margay/blob/main/docs/performance.md) has the method and both cases.

## Not there yet

- The Ultra Ethernet transport, and the other transports people compare against.
- Routes that change during a run, and a controller that decides the circuits of an optical circuit switch from what the run does. Until then no design whose paths follow its circuits can run, Opera among them ([limits](https://github.com/BTreeMap/Margay/blob/main/docs/design.md#optical-circuit-switches)).
- Enough reproduced results to rely on it: the [roadmap](https://github.com/BTreeMap/Margay/blob/main/docs/roadmap.md) asks for 30 to 50 papers, and four are done.
- Proofs. The kernel is written to be proved with Verus, and nothing is proved today.

## License

MIT
