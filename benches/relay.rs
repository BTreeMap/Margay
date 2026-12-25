//! cost of the kernel alone: tokens passed around a random graph.
//! every node forwards each token on a random edge, so the count
//! of pending events stays what it was at the start

// the one place that may read the wall clock
#![allow(clippy::disallowed_methods)]

use margay::kernel::{Duration, Inputs, Node, NodeId, Outbox, Outgoing, Sequential, Source, Time};
use std::time::Instant;

struct Relay {
    random: u64,
    /// delay of each outgoing edge
    out: Vec<Duration>,
}

/// the size of a frame's description, not its bytes
#[derive(Hash)]
struct Token([u64; 4]);

fn random(state: &mut u64, below: u64) -> u64 {
    *state = state.wrapping_add(0x9e37_79b9_7f4a_7c15);
    let mut x = *state;
    x = (x ^ (x >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    x = (x ^ (x >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    (x ^ (x >> 31)) % below
}

impl Node for Relay {
    type Message = Token;
    type Record = ();

    fn handle(&mut self, _: Time, _: Source, token: Token, out: &mut Outbox<Token, ()>) {
        let edge = random(&mut self.random, self.out.len() as u64) as usize;
        out.send(Outgoing(edge as u32), self.out[edge], token);
    }
}

const DEGREE: u32 = 8;

/// delays from 5 ns to 500 ns: 1 m to 100 m of cable
fn relays(nodes: u32, tokens_each: u64) -> Inputs<Relay> {
    let mut dice = 1;
    let mut inputs = Inputs::new();
    let delays: Vec<Vec<Duration>> = (0..nodes)
        .map(|_| {
            (0..DEGREE)
                .map(|_| Duration::from_ps(5_000 + random(&mut dice, 495_000)))
                .collect()
        })
        .collect();
    for out in &delays {
        let random = random(&mut dice, u64::MAX);
        inputs
            .node(Relay {
                random,
                out: out.clone(),
            })
            .unwrap();
    }
    for (from, out) in (0..).zip(&delays) {
        for delay in out {
            let to = random(&mut dice, nodes.into()) as u32;
            inputs.edge(NodeId(from), NodeId(to), *delay).unwrap();
        }
        for token in 0..tokens_each {
            let start = Time::from_ps(random(&mut dice, 500_000));
            inputs
                .event(start, NodeId(from), Token([token; 4]))
                .unwrap();
        }
    }
    inputs
}

fn measure(nodes: u32, tokens_each: u64, digest: bool) {
    let inputs = relays(nodes, tokens_each);
    let mut run = match digest {
        true => Sequential::with_digest(inputs),
        false => Sequential::new(inputs),
    };
    let pending = u64::from(nodes) * tokens_each;
    let (warm, timed) = (2 * pending, (20 * pending).max(20_000_000));
    let mut until = Time::ZERO;
    let mut advance = |run: &mut Sequential<Relay>, events: u64| {
        let target = run.delivered() + events;
        while run.delivered() < target {
            until = until + Duration::from_us(1);
            run.run(until, &mut ()).unwrap();
        }
    };
    advance(&mut run, warm);
    let (start, before) = (Instant::now(), run.delivered());
    advance(&mut run, timed);
    let events = run.delivered() - before;
    let ns = start.elapsed().as_nanos() as f64 / events as f64;
    let digest = if digest { "yes" } else { "no" };
    println!("{nodes:>9} {pending:>10} {digest:>7} {events:>11} {ns:>9.1}");
}

fn main() {
    println!(
        "{:>9} {:>10} {:>7} {:>11} {:>9}",
        "nodes", "pending", "digest", "events", "ns/event"
    );
    for (nodes, tokens_each) in [
        (1_000, 1),
        (1_000, 100),
        (1_000, 1_000),
        (100_000, 1),
        (100_000, 10),
    ] {
        measure(nodes, tokens_each, false);
    }
    measure(100_000, 10, true);
}
