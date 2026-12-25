//! two nodes pass a ball over 2 m of cable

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
