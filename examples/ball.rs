//! two nodes pass a ball over 2 m of cable

use margay::kernel::{Duration, Incoming, Inputs, Node, Outbox, Outgoing, Sequential, Time};
use std::convert::Infallible;
use std::error::Error;

const CABLE: Duration = Duration::from_ns(10);

struct Player {
    passes_left: u32,
}

#[derive(Hash)]
struct Ball;

type Out = Outbox<Ball, Infallible, u32>;

impl Node for Player {
    /// from the other player
    type Message = Ball;
    /// sets none
    type Timer = Infallible;
    /// the first serve
    type Input = Ball;
    type Record = u32;

    fn message(&mut self, _: Time, _: Incoming, ball: Ball, out: &mut Out) {
        let left = self.passes_left;
        out.record(|| left);
        if left > 0 {
            self.passes_left -= 1;
            out.send(Outgoing(0), CABLE, ball);
        }
    }

    fn timer(&mut self, _: Time, timer: Infallible, _: &mut Out) {
        match timer {}
    }

    fn input(&mut self, now: Time, ball: Ball, out: &mut Out) {
        self.message(now, Incoming(0), ball, out)
    }
}

fn main() -> Result<(), Box<dyn Error>> {
    let mut inputs = Inputs::new();
    let a = inputs.node(Player { passes_left: 2 })?;
    let b = inputs.node(Player { passes_left: 1 })?;
    inputs.edge(a, b, CABLE)?;
    inputs.edge(b, a, CABLE)?;
    inputs.event(Time::ZERO, a, Ball)?;

    let mut run = Sequential::with_checksum(inputs);
    let mut trace = Vec::new();
    run.run(Time::MAX, &mut trace)?;
    for (time, node, left) in trace {
        println!("{time}: node {} has the ball, {left} passes left", node.0);
    }
    println!("checksum {}", run.checksum().expect("the run hashes"));
    Ok(())
}
