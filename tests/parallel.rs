//! `Parallel` against `Sequential`: the same events and the same trace, whatever the partitions

mod common;

use common::{Both, Break, Chatty, chatter_with};
use margay::kernel::{
    Duration, Incoming, Inputs, Node, NodeId, Outbox, Parallel, Rule, Sequential, Time,
};
use margay::model::{Arrivals, Flow, Link, Loss, Network, OpenLoop, Queue, Speed};
use std::convert::Infallible;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::mpsc;
use std::thread;

const LONG: u64 = 5_000;

/// a random graph in `groups` groups: an edge within one is shorter than any between two
fn grouped(seed: u64, groups: u32, breaks: impl Fn(u32) -> Option<(u64, Break)>) -> Inputs<Chatty> {
    let delay = move |from: u32, to: u32, drawn| match from % groups == to % groups {
        true => Duration::from_ps(1 + drawn % 100),
        false => Duration::from_ps(LONG + drawn),
    };
    chatter_with(seed, 120, 4, delay, breaks)
}

fn random(state: &mut u64, below: u64) -> u64 {
    *state = state
        .wrapping_mul(6_364_136_223_846_793_005)
        .wrapping_add(1_442_695_040_888_963_407);
    (*state >> 33) % below
}

#[test]
fn any_parts_and_any_stops_give_the_run_of_one() {
    for seed in 0..40 {
        let groups = [3, 7, 40, 120][seed as usize % 4];
        let mut run = Both::on(grouped(seed, groups, |_| None), &[1, 2, 3, 5]);
        let (parts, window) = run.partitions();
        assert!(
            parts.iter().all(|parts| *parts >= groups as usize),
            "{parts:?}"
        );
        assert!(
            window >= Duration::from_ps(LONG),
            "most edges are long: none of them is short"
        );
        let (mut dice, mut until, mut trace) = (seed, Time::ZERO, Vec::new());
        // stops within a window, at its end, and many windows on
        for _ in 0..30 {
            until = until + Duration::from_ps(1 + random(&mut dice, 4 * LONG));
            run.run(until, &mut trace).unwrap();
        }
        run.run(Time::MAX, &mut trace).unwrap();
        assert!(
            run.delivered() > 1_000,
            "seed {seed} delivered {}",
            run.delivered()
        );
        assert_eq!(trace.len() as u64, run.delivered());
    }
}

#[test]
fn the_first_violation_of_one_is_the_violation_of_all() {
    let rules = [
        Break::NoSuchEdge,
        Break::ShortDelay,
        Break::OutOfOrder,
        Break::ZeroTimer,
        Break::TimeOverflow,
    ];
    for seed in 0..40 {
        // several nodes break rules, in several partitions, some in the same window
        let breaks = |node: u32| {
            let rule = rules[(node as usize + seed as usize) % rules.len()];
            (node % 9 == seed as u32 % 9).then_some((2 + u64::from(node % 5), rule))
        };
        let mut run = Both::on(grouped(seed, 7, breaks), &[1, 2, 3]);
        let mut trace = Vec::new();
        let violation = run.run(Time::MAX, &mut trace).unwrap_err();
        assert_eq!(violation.node.0 % 9, seed as u32 % 9);
        let broke = rules[(violation.node.0 as usize + seed as usize) % rules.len()];
        let fits = matches!(
            (broke, violation.rule),
            (Break::NoSuchEdge, Rule::NoSuchEdge(_))
                | (Break::ShortDelay, Rule::ShortDelay { .. })
                | (Break::OutOfOrder, Rule::OutOfOrder { .. })
                | (Break::ZeroTimer, Rule::ZeroTimer)
                | (Break::TimeOverflow, Rule::TimeOverflow)
        );
        assert!(fits, "{broke:?} gave {:?}", violation.rule);
        assert!(
            trace
                .iter()
                .all(|(time, node, _)| (*time, *node) <= (violation.time, violation.node))
        );
        assert_eq!(
            run.run(Time::MAX, &mut trace),
            Err(violation),
            "a broken run stays broken"
        );
    }
}

/// passes a token around a ring. the node told to panics when the token comes
#[derive(Clone)]
struct Ring(bool);

impl Node for Ring {
    type Message = u32;
    type Timer = Infallible;
    type Input = u32;
    type Record = u32;

    fn message(
        &mut self,
        now: Time,
        _: Incoming,
        laps: u32,
        out: &mut Outbox<u32, Infallible, u32>,
    ) {
        self.input(now, laps, out)
    }

    fn timer(&mut self, _: Time, timer: Infallible, _: &mut Outbox<u32, Infallible, u32>) {
        match timer {}
    }

    fn input(&mut self, _: Time, laps: u32, out: &mut Outbox<u32, Infallible, u32>) {
        assert!(!self.0, "told to");
        out.record(|| laps);
        if laps > 0 {
            out.send(margay::kernel::Outgoing(0), Duration::from_ns(1), laps - 1);
        }
    }
}

fn ring(nodes: u32, panics: Option<u32>) -> Inputs<Ring> {
    let mut inputs = Inputs::new();
    for node in 0..nodes {
        inputs.node(Ring(panics == Some(node))).unwrap();
    }
    for node in 0..nodes {
        let next = NodeId((node + 1) % nodes);
        inputs
            .edge(NodeId(node), next, Duration::from_ns(1))
            .unwrap();
    }
    inputs.event(Time::ZERO, NodeId(2), 100).unwrap();
    inputs
}

#[test]
fn a_panic_on_any_thread_ends_the_run() {
    let mut whole = Parallel::new(ring(8, None), 2);
    assert_eq!(
        (whole.partitions(), whole.lookahead()),
        (8, Duration::from_ns(1))
    );
    whole.run(Time::MAX, &mut ()).unwrap();
    assert_eq!(whole.delivered(), 101);
    // nodes are dealt in turn: node 0 runs on the calling thread, node 1 on the other
    for node in [0, 1] {
        let (done, ended) = mpsc::channel();
        thread::spawn(move || {
            let mut run = Parallel::new(ring(8, Some(node)), 2);
            let outcome = catch_unwind(AssertUnwindSafe(|| run.run(Time::MAX, &mut ())));
            done.send(outcome.is_err())
        });
        // a thread left waiting for the one that panicked would never answer
        let panicked = ended.recv_timeout(std::time::Duration::from_secs(60));
        assert_eq!(panicked, Ok(true), "node {node}");
    }
}

#[test]
fn few_nodes_or_none() {
    let mut none = Parallel::<Ring>::with_checksum(Inputs::new(), 4);
    none.run(Time::MAX, &mut ()).unwrap();
    assert_eq!(
        (none.partitions(), none.delivered(), none.next()),
        (0, 0, None)
    );
    assert_eq!(
        none.checksum(),
        Sequential::<Ring>::with_checksum(Inputs::new()).checksum()
    );

    for threads in [0, 1, 2, 64] {
        let mut run = Both::on(ring(3, None), &[threads]);
        let mut trace = Vec::new();
        run.run(Time::MAX, &mut trace).unwrap();
        assert_eq!(trace.len(), 101);
    }
}

/// counts down by timer, alone
#[derive(Clone)]
struct Alone;

impl Node for Alone {
    type Message = Infallible;
    type Timer = u64;
    type Input = u64;
    type Record = u64;

    fn message(
        &mut self,
        _: Time,
        _: Incoming,
        message: Infallible,
        _: &mut Outbox<Infallible, u64, u64>,
    ) {
        match message {}
    }

    fn timer(&mut self, now: Time, left: u64, out: &mut Outbox<Infallible, u64, u64>) {
        self.input(now, left, out)
    }

    fn input(&mut self, _: Time, left: u64, out: &mut Outbox<Infallible, u64, u64>) {
        out.record(|| left);
        if left > 0 {
            out.timer(Duration::from_ps(left), left - 1);
        }
    }
}

#[test]
fn nodes_without_edges_run_to_the_end_of_time() {
    let mut inputs = Inputs::new();
    for node in 0..5 {
        let id = inputs.node(Alone).unwrap();
        inputs.event(Time::from_ps(node), id, 10 + node).unwrap();
    }
    // an event at the last time there is
    inputs.event(Time::MAX, NodeId(3), 0).unwrap();
    let mut run = Both::on(inputs, &[1, 2, 3]);
    assert_eq!(run.partitions().0, [5, 5, 5]);
    let mut trace = Vec::new();
    run.run(Time::from_ps(40), &mut trace).unwrap();
    run.run(Time::MAX, &mut trace).unwrap();
    assert_eq!((run.now(), run.next()), (Time::MAX, None));
    assert_eq!(trace.len(), 11 + 12 + 13 + 14 + 15 + 1);
}

const HOST: Link = Link {
    speed: Speed::gbps(800),
    preamble: 8,
    ifg: 12,
    delay: Duration::from_ns(10),
    loss: Loss::None,
};
const QUEUES: [Queue; 1] = [Queue {
    size: 1 << 20,
    marking: None,
    trim: None,
}];

/// `leaves` switches of `each` hosts under `spines` switches, every host sending to another
fn two_tier(
    spines: u32,
    leaves: u32,
    each: u32,
    trunk: Duration,
) -> Both<margay::model::Device<OpenLoop>> {
    let inside = Duration::from_ns(250);
    let mut network = Network::new(1);
    let spines: Vec<_> = (0..spines).map(|_| network.switch(inside)).collect();
    let mut hosts = Vec::new();
    for _ in 0..leaves {
        let leaf = network.switch(inside);
        for spine in &spines {
            let link = Link {
                delay: trunk,
                ..HOST
            };
            network.link(leaf, *spine, link, &QUEUES).unwrap();
        }
        for _ in 0..each {
            let burst = OpenLoop::new(1_000, 64, 0, true);
            hosts.push(
                network
                    .host(leaf, HOST, (&QUEUES, &QUEUES), burst, Arrivals)
                    .unwrap(),
            );
        }
    }
    for (from, to) in hosts
        .iter()
        .zip(hosts.iter().cycle().skip(hosts.len() / 2 + 1))
    {
        let message = Flow {
            dst: *to,
            id: 0,
            size: 20_000,
        };
        network.start(Time::ZERO, *from, message).unwrap();
    }
    Both::with_checksum(network.build().unwrap().inputs)
}

#[test]
fn a_host_shares_the_part_of_its_switch() {
    // into a host 10 ns, into a switch 250 ns more, between switches 300 ns
    let mut run = two_tier(4, 6, 8, Duration::from_ns(50));
    assert_eq!(run.partitions(), (vec![10, 10, 10], Duration::from_ns(300)));
    let mut trace = Vec::new();
    run.run(Time::MAX, &mut trace).unwrap();
    assert!(run.delivered() > 5_000);

    // no trunks: every edge is short or leads to the one switch
    let mut star = two_tier(0, 1, 8, Duration::from_ns(50));
    assert_eq!(
        star.partitions(),
        (vec![1, 1, 1], Duration::from_ps(u64::MAX))
    );
    star.run(Time::MAX, &mut trace).unwrap();
}
