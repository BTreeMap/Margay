//! a node of groups that share nothing can do all of one group before the next, and can be
//! taken in parts. it is then the node that handles one event after the other, whatever the
//! visits

mod common;

use common::Both;
use margay::kernel::{
    Delivery, Duration, InboxOf, InputError, Inputs, Node, NodeId, OutEdge, OutboxOf, Parallel,
    Part, Rule, Time, Violation,
};
use std::convert::Infallible;

const GROUPS: u32 = 5;
const LEAST: Duration = Duration::from_ns(50);

/// a group mixes what comes for it into one number, and sends that on over its own edge
#[derive(Clone)]
struct Groups {
    numbers: [u64; GROUPS as usize],
    /// it goes group by group where it can
    divides: bool,
    parts: u32,
}

#[derive(Clone, Copy, Hash)]
struct Token {
    /// that it is for: of the level of the group that sends it, or a higher one
    group: u32,
    /// how far it still goes
    hops: u32,
    number: u64,
}

fn level(group: u32) -> u32 {
    group / 2
}

fn mix(a: u64, b: u64) -> u64 {
    let x = (a ^ b).wrapping_mul(0x9e37_79b9_7f4a_7c15);
    x ^ x >> 29
}

impl Groups {
    /// each level is a part, as far as there are parts
    fn part_of(&self, group: u32) -> u32 {
        level(group).min(self.parts - 1)
    }

    fn hear(&mut self, now: Time, from: u32, token: Token, out: &mut OutboxOf<Groups>) {
        let group = token.group;
        let number = &mut self.numbers[group as usize];
        *number = mix(*number, token.number ^ now.as_ps() ^ u64::from(from));
        let number = *number;
        // in the lane of the group: the groups do not take turns in time
        out.record(now, group, || (group, number));
        let lowest = 2 * level(group);
        if let Some(hops) = token.hops.checked_sub(1) {
            let group = lowest + (number >> 40) as u32 % (GROUPS - lowest);
            let next = Token {
                group,
                hops,
                number,
            };
            // the delay is that of the edge, so that nothing overtakes
            out.send((now, now + LEAST), OutEdge(token.group), &next, None);
        }
    }

    fn take(&mut self, part: u32, delivery: &Delivery<Token>, out: &mut OutboxOf<Groups>) {
        let token = delivery.message;
        if self.part_of(token.group) > part {
            return out.pass_on(delivery);
        }
        assert_eq!(self.part_of(token.group), part);
        self.hear(delivery.time, delivery.from.0, token, out);
    }
}

impl Node for Groups {
    type Message = Token;
    type Body = Infallible;
    type Input = Token;
    type Record = (u32, u64);

    fn visit(&mut self, inbox: &mut InboxOf<Self>, out: &mut OutboxOf<Self>) -> Time {
        let part = inbox.part();
        if self.divides && inbox.can_divide(GROUPS) {
            inbox.divide(GROUPS, |_, token| token.group);
            for group in 0..GROUPS {
                for delivery in inbox.group(group) {
                    assert_eq!(delivery.message.group, group);
                    self.take(part, &delivery, out);
                }
            }
            return Time::MAX;
        }
        inbox.sort();
        loop {
            if inbox.next_input() <= inbox.next_message() {
                let Some((now, token)) = inbox.input() else {
                    return Time::MAX;
                };
                self.hear(now, u32::MAX, token, out);
            } else if let Some(delivery) = inbox.message() {
                self.take(part, &delivery, out);
            }
        }
    }

    fn part(&self, token: &Token) -> u32 {
        self.part_of(token.group)
    }
}

/// `nodes` of them, each with an edge from every group to a node of its own choice
fn inputs(nodes: u32, divides: bool, parts: u32) -> Inputs<Groups> {
    let mut inputs = Inputs::new();
    let node = |number: u32| Groups {
        numbers: [number.into(); GROUPS as usize],
        divides,
        parts,
    };
    for number in 0..nodes {
        let id = inputs.node(node(number)).unwrap();
        inputs.divide(id, parts).unwrap();
    }
    for from in 0..nodes {
        for group in 0..GROUPS {
            let to = NodeId((from * 7 + group * 3 + 1) % nodes);
            let number = node(from).part_of(group);
            let ends = [NodeId(from), to].map(|node| Part { node, number });
            inputs.edge(ends[0], ends[1], LEAST).unwrap();
        }
        for nth in 0..20 {
            let at = Time::ZERO + Duration::from_ps(u64::from(nth * 1_700 + from % 3));
            let token = Token {
                group: nth % GROUPS,
                hops: 15,
                number: u64::from(from * 100 + nth),
            };
            inputs.event(at, NodeId(from), token).unwrap();
        }
    }
    inputs
}

type Trace = Vec<(Time, NodeId, (u32, u64))>;

fn run(inputs: Inputs<Groups>) -> (Trace, u64) {
    let mut run = Both::with_checksum(inputs);
    let mut trace = Vec::new();
    run.run(Time::ZERO + Duration::from_ns(333), &mut trace)
        .unwrap();
    run.run(Time::MAX, &mut trace).unwrap();
    (trace, run.events())
}

#[test]
fn group_by_group_and_part_by_part_is_in_order() {
    for nodes in [1, 2, 9, 40] {
        let in_order = run(inputs(nodes, false, 1));
        assert!(in_order.0.len() > 300, "{} records", in_order.0.len());
        for (divides, parts) in [(true, 1), (false, 2), (true, 2), (false, 3), (true, 3)] {
            let other = run(inputs(nodes, divides, parts));
            assert!(in_order == other, "{nodes} nodes in {parts} parts");
        }
    }
}

/// a rack: two hosts at a switch, and one more switch behind it. `parts`: of the first one
fn rack(parts: u32) -> Inputs<Groups> {
    let mut inputs = Inputs::new();
    let mut node = |parts| {
        let numbers = [0; GROUPS as usize];
        let id = inputs.node(Groups {
            numbers,
            divides: true,
            parts,
        });
        inputs.divide(id.unwrap(), parts).unwrap();
        id.unwrap()
    };
    let (leaf, hosts, spine) = (node(parts), [node(1), node(1)], node(1));
    let [up, down] = [0, parts - 1].map(|number| Part { node: leaf, number });
    let (long, short) = (Duration::from_ns(400), Duration::from_ns(10));
    for host in hosts {
        inputs.edge(host, up, long).unwrap();
        inputs.edge(down, host, long).unwrap();
    }
    inputs.edge(up, spine, short).unwrap();
    inputs.edge(spine, down, short).unwrap();
    inputs
}

#[test]
fn a_loop_that_no_message_takes_does_not_shorten_a_pass() {
    let lookahead = |parts| Parallel::new(rack(parts), 1).lookahead();
    assert_eq!(lookahead(1), Duration::from_ns(20));
    assert_eq!(lookahead(2), Duration::from_ns(800));
}

#[test]
fn a_part_has_its_own_edges() {
    let mut inputs = rack(2);
    let leaf = NodeId(0);
    let part = Part {
        node: leaf,
        number: 2,
    };
    let refused = inputs.edge(part, leaf, LEAST);
    assert_eq!(refused, Err(InputError::NoSuchPart(part)));
    assert_eq!(inputs.divide(leaf, 3), Err(InputError::HasEdges(leaf)));
    // the token is for the first part, and its group has the edge of the second
    let token = |group| Token {
        group,
        hops: 1,
        number: 0,
    };
    inputs.event(Time::ZERO, leaf, token(0)).unwrap();
    let broken = Both::new(inputs).run(Time::MAX, &mut ());
    let rule = Rule::NoSuchEdge(OutEdge(0));
    let time = Time::ZERO;
    let node = leaf;
    assert_eq!(broken, Err(Violation { time, node, rule }));
}

/// has a deadline, which all that comes puts off, as an ACK does an RTO
#[derive(Clone)]
struct Patient(Time);

const PATIENCE: Duration = Duration::from_ns(900);

impl Node for Patient {
    type Message = ();
    type Body = Infallible;
    type Input = ();
    type Record = &'static str;

    fn visit(&mut self, inbox: &mut InboxOf<Self>, out: &mut OutboxOf<Self>) -> Time {
        inbox.sort();
        let least = inbox.next_input().min(inbox.next_message()).min(self.0);
        assert!(least <= inbox.until(), "visited for nothing");
        loop {
            let (input, message) = (inbox.next_input(), inbox.next_message());
            let now = input.min(message).min(self.0);
            if now > inbox.until() {
                return self.0;
            }
            if now == self.0 {
                out.did(now);
                out.record(now, 0, || "too late");
                self.0 = Time::MAX;
                continue;
            }
            if now == input {
                inbox.input();
                out.send((now, now + LEAST), OutEdge(0), &(), None);
            } else {
                inbox.message();
                out.record(now, 0, || "in time");
            }
            self.0 = now + PATIENCE;
        }
    }
}

#[test]
fn a_deadline_that_moves_is_kept_wherever_a_run_stops() {
    let mut inputs = Inputs::new();
    let [a, b] = [(); 2].map(|()| inputs.node(Patient(Time::MAX)).unwrap());
    inputs.edge(a, b, LEAST).unwrap();
    inputs.edge(b, a, LEAST).unwrap();
    let mut at = Time::ZERO;
    for nth in 0..200 {
        at = at + Duration::from_ps(mix(nth, 1) % 1_200_000);
        inputs.event(at, a, ()).unwrap();
    }
    for step in [Duration::from_ps(7_001), Duration::from_us(300)] {
        let mut run = Both::new(inputs.clone());
        let (mut stop, mut trace) = (Time::ZERO, Vec::new());
        while run.next_event().is_some() {
            stop = stop + step;
            run.run(stop, &mut trace).unwrap();
        }
        let late = trace.iter().filter(|(.., what)| *what == "too late");
        assert!(late.count() > 20);
    }
}
