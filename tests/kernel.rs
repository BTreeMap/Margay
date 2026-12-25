//! the kernel through its public interface

use margay::kernel::{
    Digest, Duration, Incoming, InputError, Inputs, Node, NodeId, Outbox, Outgoing, Rule,
    Sequential, Sink, Source, Time, Violation,
};

const NS: Duration = Duration::from_ns(1);

fn at(ns: u64) -> Time {
    Time::ZERO + NS * ns
}

/// on `Do`, sends and sets timers as told. records every tag it receives
#[derive(Default)]
struct Scripted;

#[derive(Hash, Clone)]
enum Told {
    Do(Vec<(Option<Outgoing>, Duration, u32)>),
    Tag(u32),
}

impl Node for Scripted {
    type Message = Told;
    type Record = (Source, u32);

    fn handle(
        &mut self,
        _: Time,
        from: Source,
        message: Told,
        out: &mut Outbox<Told, (Source, u32)>,
    ) {
        match message {
            Told::Do(steps) => {
                for (edge, delay, tag) in steps {
                    match edge {
                        Some(edge) => out.send(edge, delay, Told::Tag(tag)),
                        None => out.timer(delay, Told::Tag(tag)),
                    }
                }
            }
            Told::Tag(tag) => out.record(|| (from, tag)),
        }
    }
}

type Trace = Vec<(Time, NodeId, (Source, u32))>;

fn scripted(nodes: u32) -> (Inputs<Scripted>, Vec<NodeId>) {
    let mut inputs = Inputs::new();
    let ids = (0..nodes).map(|_| inputs.node(Scripted).unwrap()).collect();
    (inputs, ids)
}

fn finish(inputs: Inputs<Scripted>) -> Result<Trace, Violation> {
    let mut trace = Trace::new();
    Sequential::new(inputs).run(Time::MAX, &mut trace)?;
    Ok(trace)
}

fn broken(inputs: Inputs<Scripted>) -> Rule {
    finish(inputs).unwrap_err().rule
}

#[test]
fn same_time_events_follow_the_source() {
    let (mut inputs, n) = scripted(3);
    // the later edge belongs to the node that runs first
    let (to_r, first) = inputs.edge(n[2], n[0], NS).unwrap();
    let (_, second) = inputs.edge(n[1], n[0], NS).unwrap();
    inputs
        .event(at(0), n[1], Told::Do(vec![(Some(to_r), NS * 5, 4)]))
        .unwrap();
    inputs
        .event(at(0), n[2], Told::Do(vec![(Some(to_r), NS * 5, 3)]))
        .unwrap();
    inputs
        .event(at(0), n[0], Told::Do(vec![(None, NS * 5, 2)]))
        .unwrap();
    inputs.event(at(5), n[0], Told::Tag(1)).unwrap();
    let got: Vec<_> = finish(inputs)
        .unwrap()
        .into_iter()
        .map(|(.., record)| record)
        .collect();
    let want = [
        (Source::Input, 1),
        (Source::Timer, 2),
        (Source::Edge(first), 3),
        (Source::Edge(second), 4),
    ];
    assert_eq!(got, want);
}

/// the example of docs/design.md: A and B reach S in the same picosecond
#[test]
fn the_lower_edge_wins_a_tie() {
    let (mut inputs, n) = scripted(3);
    let (a, b, s) = (n[0], n[1], n[2]);
    let cable = NS * 10;
    let (b_to_s, from_b) = inputs.edge(b, s, cable).unwrap();
    let (a_to_s, from_a) = inputs.edge(a, s, cable).unwrap();
    inputs
        .event(at(0), a, Told::Do(vec![(Some(a_to_s), cable, 1)]))
        .unwrap();
    inputs
        .event(at(0), b, Told::Do(vec![(Some(b_to_s), cable, 2)]))
        .unwrap();
    let got = finish(inputs).unwrap();
    assert_eq!(got[0], (at(10), s, (Source::Edge(from_b), 2)));
    assert_eq!(got[1], (at(10), s, (Source::Edge(from_a), 1)));
}

#[test]
fn an_edge_keeps_the_order_of_sending() {
    let (mut inputs, n) = scripted(2);
    let (edge, _) = inputs.edge(n[0], n[1], NS).unwrap();
    let steps = vec![(Some(edge), NS * 9, 1), (Some(edge), NS * 9, 2)];
    inputs.event(at(0), n[0], Told::Do(steps)).unwrap();
    inputs
        .event(at(4), n[0], Told::Do(vec![(Some(edge), NS * 5, 3)]))
        .unwrap();
    let got: Vec<_> = finish(inputs)
        .unwrap()
        .into_iter()
        .map(|(time, _, (_, tag))| (time, tag))
        .collect();
    assert_eq!(got, [(at(9), 1), (at(9), 2), (at(9), 3)]);
}

#[test]
fn input_events_of_one_time_keep_the_order_given() {
    let (mut inputs, n) = scripted(1);
    for tag in [3, 1, 2] {
        inputs.event(at(7), n[0], Told::Tag(tag)).unwrap();
    }
    let got: Vec<_> = finish(inputs)
        .unwrap()
        .into_iter()
        .map(|(.., (_, tag))| tag)
        .collect();
    assert_eq!(got, [3, 1, 2]);
}

#[test]
fn timers_of_one_time_keep_the_order_set() {
    let (mut inputs, n) = scripted(1);
    let tags = [5, 3, 8, 1, 9, 2, 7, 4, 6, 0];
    let steps = tags.map(|tag| (None, NS * 3, tag)).to_vec();
    inputs.event(at(0), n[0], Told::Do(steps)).unwrap();
    let got: Vec<_> = finish(inputs)
        .unwrap()
        .into_iter()
        .map(|(.., (_, tag))| tag)
        .collect();
    assert_eq!(got, tags);
}

#[test]
fn a_run_stops_at_its_limit_and_goes_on() {
    let (mut inputs, n) = scripted(1);
    for ns in [1, 2, 2, 3] {
        inputs.event(at(ns), n[0], Told::Tag(0)).unwrap();
    }
    let mut run = Sequential::new(inputs);
    let mut trace = Trace::new();
    run.run(at(2), &mut trace).unwrap();
    assert_eq!(
        (run.delivered(), run.now(), run.next()),
        (3, at(2), Some(at(3)))
    );
    run.run(Time::MAX, &mut trace).unwrap();
    assert_eq!((run.delivered(), run.now(), run.next()), (4, at(3), None));
}

#[test]
fn no_trace_no_records() {
    struct Loud;
    impl Node for Loud {
        type Message = ();
        type Record = ();
        fn handle(&mut self, _: Time, _: Source, _: (), out: &mut Outbox<(), ()>) {
            out.record(|| panic!("built a record nobody keeps"));
        }
    }
    let mut inputs = Inputs::new();
    let node = inputs.node(Loud).unwrap();
    inputs.event(at(0), node, ()).unwrap();
    Sequential::new(inputs).run(Time::MAX, &mut ()).unwrap();
}

#[test]
fn input_is_checked() {
    let (mut inputs, n) = scripted(2);
    let nobody = NodeId(2);
    assert_eq!(
        inputs.edge(n[0], nobody, NS).unwrap_err(),
        InputError::NoSuchNode(nobody)
    );
    assert_eq!(
        inputs.edge(nobody, n[0], NS).unwrap_err(),
        InputError::NoSuchNode(nobody)
    );
    assert_eq!(
        inputs.event(at(0), nobody, Told::Tag(0)).unwrap_err(),
        InputError::NoSuchNode(nobody)
    );
    let zero = InputError::ZeroDelay {
        from: n[0],
        to: n[1],
    };
    assert_eq!(inputs.edge(n[0], n[1], Duration::ZERO).unwrap_err(), zero);
    assert_eq!(
        inputs.edge(n[0], n[1], NS).unwrap(),
        (Outgoing(0), Incoming(0))
    );
    assert_eq!(
        inputs.edge(n[0], n[0], NS).unwrap(),
        (Outgoing(1), Incoming(0))
    );
    assert_eq!(
        inputs.edge(n[1], n[0], NS).unwrap(),
        (Outgoing(0), Incoming(1))
    );
}

fn one_step(delay_of_edge: Duration, step: (Option<Outgoing>, Duration, u32)) -> Inputs<Scripted> {
    let (mut inputs, n) = scripted(2);
    inputs.edge(n[0], n[1], delay_of_edge).unwrap();
    inputs.event(at(1), n[0], Told::Do(vec![step])).unwrap();
    inputs
}

#[test]
fn a_send_needs_an_edge() {
    let edge = Outgoing(1);
    assert_eq!(
        broken(one_step(NS, (Some(edge), NS, 0))),
        Rule::NoSuchEdge(edge)
    );
}

#[test]
fn a_send_waits_the_minimum_of_its_edge() {
    let (edge, delay, minimum) = (Outgoing(0), NS * 2, NS * 3);
    let rule = Rule::ShortDelay {
        edge,
        delay,
        minimum,
    };
    assert_eq!(broken(one_step(minimum, (Some(edge), delay, 0))), rule);
}

#[test]
fn the_minimum_itself_is_enough() {
    let (edge, minimum) = (Outgoing(0), NS * 3);
    assert_eq!(
        finish(one_step(minimum, (Some(edge), minimum, 0)))
            .unwrap()
            .len(),
        1
    );
    let delay = minimum - Duration::from_ps(1);
    let rule = Rule::ShortDelay {
        edge,
        delay,
        minimum,
    };
    assert_eq!(broken(one_step(minimum, (Some(edge), delay, 0))), rule);
    assert_eq!(
        finish(one_step(NS, (None, Duration::from_ps(1), 0)))
            .unwrap()
            .len(),
        1
    );
}

#[test]
fn a_send_cannot_overtake() {
    let (mut inputs, n) = scripted(2);
    let (edge, _) = inputs.edge(n[0], n[1], NS).unwrap();
    let steps = vec![(Some(edge), NS * 9, 1), (Some(edge), NS * 8, 2)];
    inputs.event(at(1), n[0], Told::Do(steps)).unwrap();
    let rule = Rule::OutOfOrder {
        edge,
        arrival: at(9),
        last: at(10),
    };
    let violation = Violation {
        time: at(1),
        node: n[0],
        rule,
    };
    let mut run = Sequential::new(inputs);
    assert_eq!(run.run(Time::MAX, &mut ()), Err(violation));
    assert_eq!(run.run(Time::MAX, &mut ()), Err(violation));
}

#[test]
fn a_timer_needs_a_delay() {
    assert_eq!(
        broken(one_step(NS, (None, Duration::ZERO, 0))),
        Rule::ZeroTimer
    );
}

#[test]
fn time_ends() {
    let forever = Duration::from_ps(u64::MAX);
    assert_eq!(broken(one_step(NS, (None, forever, 0))), Rule::TimeOverflow);
    assert_eq!(
        broken(one_step(NS, (Some(Outgoing(0)), forever, 0))),
        Rule::TimeOverflow
    );
}

/// sends at random and checks what it receives
struct Chatty {
    random: u64,
    /// per outgoing edge: minimum delay, last arrival, sends so far
    out: Vec<(Duration, Time, u64)>,
    /// per incoming edge: sends seen so far
    seen: Vec<u64>,
    sent: u64,
}

#[derive(Hash)]
struct Word {
    sent: Time,
    delay: Duration,
    /// place among the sends of its edge, or zero for a timer
    count: u64,
    hops_left: u32,
}

impl Chatty {
    fn random(&mut self, below: u64) -> u64 {
        self.random = self.random.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut x = self.random;
        x = (x ^ (x >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        x = (x ^ (x >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        (x ^ (x >> 31)) % below
    }
}

impl Node for Chatty {
    type Message = Word;
    type Record = Source;

    fn handle(&mut self, now: Time, from: Source, word: Word, out: &mut Outbox<Word, Source>) {
        assert_eq!(now, word.sent + word.delay, "arrived when promised");
        if let Source::Edge(edge) = from {
            let seen = &mut self.seen[edge.0 as usize];
            *seen += 1;
            assert_eq!(word.count, *seen, "once each, in the order sent");
        }
        out.record(|| from);
        if word.hops_left == 0 {
            return;
        }
        for _ in 0..self.random(3) {
            let hops_left = word.hops_left - 1;
            self.sent += 1;
            let choice = self.random(self.out.len() as u64 + 1) as usize;
            // a third of the sends tie with the one before
            let jitter = Duration::from_ps(self.random(3) / 2 * 700);
            let Some((minimum, last, count)) = self.out.get_mut(choice) else {
                let delay = Duration::from_ps(1 + self.random(50_000));
                out.timer(
                    delay,
                    Word {
                        sent: now,
                        delay,
                        count: 0,
                        hops_left,
                    },
                );
                continue;
            };
            let arrival = (now + *minimum + jitter).max(*last);
            (*last, *count) = (arrival, *count + 1);
            let (delay, count) = (arrival - now, *count);
            out.send(
                Outgoing(choice as u32),
                delay,
                Word {
                    sent: now,
                    delay,
                    count,
                    hops_left,
                },
            );
        }
    }
}

/// a random graph of `nodes` nodes, each with `degree` outgoing edges and one input event
fn chatter(seed: u64, nodes: u32, degree: u32) -> Inputs<Chatty> {
    let mut dice = Chatty {
        random: seed,
        out: vec![],
        seen: vec![],
        sent: 0,
    };
    let mut inputs = Inputs::new();
    let edges: Vec<Vec<(u32, Duration)>> = (0..nodes)
        .map(|_| {
            (0..degree)
                .map(|_| {
                    (
                        dice.random(nodes.into()) as u32,
                        Duration::from_ps(1 + dice.random(2_000)),
                    )
                })
                .collect()
        })
        .collect();
    let mut fan_in = vec![0; nodes as usize];
    edges
        .iter()
        .flatten()
        .for_each(|(to, _)| fan_in[*to as usize] += 1);
    for (node, edges) in edges.iter().enumerate() {
        let chatty = Chatty {
            random: dice.random(u64::MAX),
            out: edges
                .iter()
                .map(|(_, minimum)| (*minimum, Time::ZERO, 0))
                .collect(),
            seen: vec![0; fan_in[node]],
            sent: 0,
        };
        inputs.node(chatty).unwrap();
    }
    for (from, edges) in (0..).zip(&edges) {
        for (to, minimum) in edges {
            inputs.edge(NodeId(from), NodeId(*to), *minimum).unwrap();
        }
        // many nodes start in the same picosecond
        let sent = Time::from_ps(dice.random(4) * 1_000);
        let word = Word {
            sent,
            delay: Duration::ZERO,
            count: 0,
            hops_left: 40,
        };
        inputs.event(sent, NodeId(from), word).unwrap();
    }
    inputs
}

struct Ordered {
    last: (Time, NodeId, Source),
    records: u64,
}

impl Sink<Source> for Ordered {
    fn record(&mut self, time: Time, node: NodeId, from: Source) {
        assert!(
            self.last <= (time, node, from),
            "time, then node, then source"
        );
        self.last = (time, node, from);
        self.records += 1;
    }
}

fn chattered(seed: u64) -> (Digest, u64) {
    let nodes = 200;
    let mut run = Sequential::with_digest(chatter(seed, nodes, 4));
    let mut sink = Ordered {
        last: (Time::ZERO, NodeId(0), Source::Input),
        records: 0,
    };
    run.run(Time::MAX, &mut sink).unwrap();
    let sent: u64 = run.nodes().iter().map(|node| node.sent).sum();
    assert_eq!(run.delivered(), u64::from(nodes) + sent, "every event once");
    assert_eq!(sink.records, run.delivered());
    (run.digest().unwrap(), run.delivered())
}

#[test]
fn every_event_arrives_once_and_in_order() {
    for seed in 0..20 {
        let (_, delivered) = chattered(seed);
        assert!(delivered > 1_000, "seed {seed} delivered {delivered}");
    }
}

#[test]
fn the_same_inputs_give_the_same_digest() {
    assert_eq!(chattered(7), chattered(7));
    assert_ne!(chattered(7).0, chattered(8).0);
}

/// the same on every machine CI has. a change of the model above changes it
#[test]
fn the_digest_does_not_depend_on_the_machine() {
    assert_eq!(chattered(1).0.to_string(), "301fd236ba51aaf1");
}
