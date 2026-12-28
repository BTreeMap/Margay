//! a node whose parts share nothing does all of one part before the next. it is then the node
//! that handles one event after the other, whatever the visits

mod common;

use common::Both;
use margay::kernel::{
    Checksum, Delivery, Duration, EffectsOf, Events, Handler, Inbox, InboxOf, Inputs, Node, NodeId,
    OutEdge, OutboxOf, Time,
};
use std::convert::Infallible;

const PARTS: u32 = 5;
const LEAST: Duration = Duration::from_ns(50);

/// each part mixes what comes for it into one number, and passes that on over its own edge
#[derive(Clone)]
struct Parts([u64; PARTS as usize]);

/// which part it is for is in its number, as is how far it still goes
type Number = u64;

fn mix(a: u64, b: u64) -> u64 {
    let x = (a ^ b).wrapping_mul(0x9e37_79b9_7f4a_7c15);
    x ^ x >> 29
}

fn part(number: Number) -> u32 {
    (number % u64::from(PARTS)) as u32
}

/// when it passes on what, after `now`
type Sends = Option<(Time, Number)>;

impl Parts {
    fn heard(&mut self, now: Time, from: u32, number: Number) -> (u64, Sends) {
        let state = &mut self.0[part(number) as usize];
        *state = mix(*state, number ^ now.as_ps() ^ u64::from(from));
        // the delay is that of the edge, so that nothing overtakes
        let goes_on = number >> 60 > 0;
        let next = (*state >> 4) | ((number >> 60).saturating_sub(1) << 60);
        (*state, goes_on.then_some((now + LEAST, next)))
    }
}

/// in order
impl Handler for Parts {
    type Message = Number;
    type Body = Infallible;
    type Timer = Infallible;
    type Input = Number;
    type Record = (u32, u64);

    fn message(&mut self, delivery: &Delivery<Number>, out: &mut EffectsOf<Parts>) {
        let (from, number) = (delivery.from.0, delivery.message);
        let (state, sends) = self.heard(delivery.time, from, number);
        let part = part(number);
        // as the other does, in the lane of the part
        out.outbox().record(delivery.time, part, || (part, state));
        if let Some((at, next)) = sends {
            let edge = OutEdge(part);
            out.outbox().send((delivery.time, at), edge, &next, None);
        }
    }

    fn timer(&mut self, _: Time, timer: Infallible, _: &mut EffectsOf<Parts>) {
        match timer {}
    }

    fn input(&mut self, now: Time, number: Number, out: &mut EffectsOf<Parts>) {
        for edge in 0..PARTS {
            let next = mix(number, edge.into()) >> 4 | 15 << 60;
            out.send(OutEdge(edge), LEAST, next, None);
        }
        let _ = now;
    }
}

/// part by part
#[derive(Clone)]
struct Apart(Events<Parts>);

impl Node for Apart {
    type Message = Number;
    type Body = Infallible;
    type Input = Number;
    type Record = (u32, u64);

    fn visit(&mut self, inbox: &mut InboxOf<Self>, out: &mut OutboxOf<Self>) -> Time {
        if !inbox.is_large() || inbox.next_input() < Time::MAX {
            return self.0.visit(inbox, out);
        }
        inbox.divide(PARTS, |_, number| part(*number));
        for group in 0..PARTS {
            for delivery in Inbox::group(inbox, group) {
                let number = delivery.message;
                assert_eq!(part(number), group);
                let (state, sends) = (self.0.handler).heard(delivery.time, delivery.from.0, number);
                out.record(delivery.time, group, || (group, state));
                if let Some((at, next)) = sends {
                    out.send((delivery.time, at), OutEdge(group), &next, None);
                }
            }
        }
        Time::MAX
    }
}

/// `nodes` of them, each with an edge from every part to a node of its own choice
fn inputs<N: Node<Input = Number>>(nodes: u32, node: impl Fn(Parts) -> N) -> Inputs<N> {
    let mut inputs = Inputs::new();
    for number in 0..nodes {
        let state = [u64::from(number); PARTS as usize];
        inputs.node(node(Parts(state))).unwrap();
    }
    for from in 0..nodes {
        for part in 0..PARTS {
            let to = NodeId((from * 7 + part * 3 + 1) % nodes);
            inputs.edge(NodeId(from), to, LEAST).unwrap();
        }
        for nth in 0..20 {
            let at = Time::ZERO + Duration::from_ps(u64::from(nth * 1_700 + from % 3));
            inputs
                .event(at, NodeId(from), u64::from(from * 100 + nth))
                .unwrap();
        }
    }
    inputs
}

type Seen = (u32, u64);

fn run<N>(inputs: Inputs<N>) -> (Vec<(Time, NodeId, Seen)>, Option<Checksum>)
where
    N: Node<Input = Number, Record = Seen, Body = Infallible> + Clone + Send,
    N::Message: Send,
{
    let mut run = Both::with_checksum(inputs);
    let mut trace = Vec::new();
    run.run(Time::ZERO + Duration::from_ns(333), &mut trace)
        .unwrap();
    run.run(Time::MAX, &mut trace).unwrap();
    (trace, run.checksum())
}

#[test]
fn part_by_part_is_in_order() {
    for nodes in [1, 2, 9, 40] {
        let in_order = run(inputs(nodes, Events::new));
        let apart = run(inputs(nodes, |parts| Apart(Events::new(parts))));
        assert!(in_order.0.len() > 1_000);
        assert!(in_order == apart, "{nodes} nodes");
    }
}
