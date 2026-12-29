//! the kernel through its public interface

mod common;

use common::{Both, Source, chatter};
use margay::kernel::{
    Checksum, Delivery, Duration, EffectsOf, Events, Handler, InEdge, InputError, Inputs, NodeId,
    OutEdge, Rule, Sink, Time, Violation,
};

const NS: Duration = Duration::from_ns(1);

fn at(ns: u64) -> Time {
    Time::ZERO + NS * ns
}

/// on `Do`, sends and sets timers as told. records every tag it receives
#[derive(Clone)]
struct Scripted;

#[derive(Hash, Clone)]
enum Told {
    Do(Vec<(Option<OutEdge>, Duration, u32)>),
    Tag(u32),
}

type Out<'a> = EffectsOf<'a, Scripted>;

impl Handler for Scripted {
    type Message = u32;
    type Body = ();
    type Timer = u32;
    type Input = Told;
    type Record = (Source, u32);

    fn message(&mut self, delivery: &Delivery<u32>, out: &mut Out) {
        out.record(|| (Source::Edge(delivery.from), delivery.message))
    }

    fn timer(&mut self, _: Time, tag: u32, out: &mut Out) {
        out.record(|| (Source::Timer, tag))
    }

    fn input(&mut self, _: Time, told: Told, out: &mut Out) {
        match told {
            Told::Do(steps) => {
                for (edge, delay, tag) in steps {
                    match edge {
                        Some(edge) => out.send(edge, delay, tag, None),
                        None => out.timer(delay, tag),
                    }
                }
            }
            Told::Tag(tag) => out.record(|| (Source::Input, tag)),
        }
    }
}

type Trace = Vec<(Time, NodeId, (Source, u32))>;

fn scripted(nodes: u32) -> (Inputs<Events<Scripted>>, Vec<NodeId>) {
    let mut inputs = Inputs::new();
    let ids = (0..nodes)
        .map(|_| inputs.node(Events::new(Scripted)).unwrap())
        .collect();
    (inputs, ids)
}

fn finish(inputs: Inputs<Events<Scripted>>) -> Result<Trace, Violation> {
    let mut trace = Trace::new();
    Both::new(inputs).run(Time::MAX, &mut trace)?;
    Ok(trace)
}

fn broken(inputs: Inputs<Events<Scripted>>) -> Rule {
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

/// the example of docs/design.md: A and B delay S in the same picosecond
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

/// two messages over one edge arrive at one time, the first sent hundreds of passes before
/// the second
#[test]
fn a_long_delay_keeps_the_order_of_sending() {
    let (mut inputs, n) = scripted(2);
    let (edge, _) = inputs.edge(n[0], n[1], NS).unwrap();
    inputs.edge(n[1], n[0], NS).unwrap();
    for (sent, tag) in [(0, 1), (991, 2)] {
        let step = (Some(edge), NS * (1_000 - sent), tag);
        inputs.event(at(sent), n[0], Told::Do(vec![step])).unwrap();
    }
    assert_eq!(Both::new(inputs.clone()).pass(), (1, NS * 2));
    let got = finish(inputs).unwrap();
    let got: Vec<_> = (got.iter().map(|(time, _, (_, tag))| (*time, *tag))).collect();
    assert_eq!(got, [(at(1_000), 1), (at(1_000), 2)]);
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
    let mut run = Both::new(inputs);
    let mut trace = Trace::new();
    run.run(at(2), &mut trace).unwrap();
    assert_eq!(
        (run.events(), run.now(), run.next_event()),
        (3, at(2), Some(at(3)))
    );
    run.run(Time::MAX, &mut trace).unwrap();
    assert_eq!(
        (run.events(), run.now(), run.next_event()),
        (4, at(3), None)
    );
}

#[test]
fn no_trace_no_records() {
    #[derive(Clone)]
    struct Loud;
    impl Handler for Loud {
        type Message = ();
        type Body = ();
        type Timer = ();
        type Input = ();
        type Record = ();
        fn message(&mut self, _: &Delivery<()>, _: &mut EffectsOf<Loud>) {}
        fn timer(&mut self, _: Time, _: (), _: &mut EffectsOf<Loud>) {}
        fn input(&mut self, _: Time, _: (), out: &mut EffectsOf<Loud>) {
            out.record(|| panic!("built a record nobody keeps"));
        }
    }
    let mut inputs = Inputs::new();
    let node = inputs.node(Events::new(Loud)).unwrap();
    inputs.event(at(0), node, ()).unwrap();
    Both::new(inputs).run(Time::MAX, &mut ()).unwrap();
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
    assert_eq!(
        inputs.event(Time::MAX, n[0], Told::Tag(0)).unwrap_err(),
        InputError::TimeOverflow
    );
    let zero = InputError::ZeroDelay {
        from: n[0],
        to: n[1],
    };
    assert_eq!(inputs.edge(n[0], n[1], Duration::ZERO).unwrap_err(), zero);
    assert_eq!(
        inputs.edge(n[0], n[1], NS).unwrap(),
        (OutEdge(0), InEdge(0))
    );
    assert_eq!(
        inputs.edge(n[0], n[0], NS).unwrap(),
        (OutEdge(1), InEdge(0))
    );
    assert_eq!(
        inputs.edge(n[1], n[0], NS).unwrap(),
        (OutEdge(0), InEdge(1))
    );
}

fn one_step(
    delay_of_edge: Duration,
    step: (Option<OutEdge>, Duration, u32),
) -> Inputs<Events<Scripted>> {
    let (mut inputs, n) = scripted(2);
    inputs.edge(n[0], n[1], delay_of_edge).unwrap();
    inputs.event(at(1), n[0], Told::Do(vec![step])).unwrap();
    inputs
}

#[test]
fn a_send_needs_an_edge() {
    let edge = OutEdge(1);
    assert_eq!(
        broken(one_step(NS, (Some(edge), NS, 0))),
        Rule::NoSuchEdge(edge)
    );
}

#[test]
fn a_send_waits_the_minimum_of_its_edge() {
    let (edge, delay, minimum) = (OutEdge(0), NS * 2, NS * 3);
    let rule = Rule::ShortDelay {
        edge,
        delay,
        minimum,
    };
    assert_eq!(broken(one_step(minimum, (Some(edge), delay, 0))), rule);
}

#[test]
fn the_minimum_itself_is_enough() {
    let (edge, minimum) = (OutEdge(0), NS * 3);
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
    let mut run = Both::new(inputs);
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
    // the event of `one_step` is at 1 ns
    let forever = Time::MAX - at(1);
    let last = forever - Duration::from_ps(1);
    for edge in [None, Some(OutEdge(0))] {
        assert_eq!(broken(one_step(NS, (edge, forever, 0))), Rule::TimeOverflow);
        assert_eq!(finish(one_step(NS, (edge, last, 0))).unwrap().len(), 1);
    }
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

fn chattered(seed: u64) -> (Checksum, u64) {
    let nodes = 200;
    let mut run = Both::with_checksum(chatter(seed, nodes, 4));
    let mut sink = Ordered {
        last: (Time::ZERO, NodeId(0), Source::Input),
        records: 0,
    };
    run.run(Time::MAX, &mut sink).unwrap();
    let sent: u64 = run.nodes().map(|node| node.handler.sent).sum();
    assert_eq!(run.events(), u64::from(nodes) + sent, "every event once");
    assert_eq!(sink.records, run.events());
    (run.checksum().unwrap(), run.events())
}

#[test]
fn every_event_arrives_once_and_in_order() {
    for seed in 0..20 {
        let (_, delivered) = chattered(seed);
        assert!(delivered > 1_000, "seed {seed} delivered {delivered}");
    }
}

#[test]
fn the_same_inputs_give_the_same_checksum() {
    assert_eq!(chattered(7), chattered(7));
    assert_ne!(chattered(7).0, chattered(8).0);
}

/// the same on every machine CI has. a change of the model above changes it
#[test]
fn the_checksum_does_not_depend_on_the_machine() {
    assert_eq!(chattered(1).0.to_string(), "1a9d1066be5c3c79");
}
