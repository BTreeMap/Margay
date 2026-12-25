//! TCP against arithmetic done by hand, and DCTCP against the analysis of its paper

mod common;

use common::Both;
use margay::kernel::{Duration, NodeId, Sequential, Time};
use margay::model::tcp::{Cause, Config, Event, Flow, Tcp};
use margay::model::{Address, Class, Device, Line, Mark, Network, Record};

/// a packet: 1,460 bytes of payload and 40 of headers
const PACKET: u64 = 1_500;
/// 10 Gb/s
const BYTE: Duration = Duration::from_ps(800);
const DATA: Duration = Duration::from_ps(800 * 1_500);
const ACK: Duration = Duration::from_ps(800 * 40);
const PATIENCE: Duration = Duration::from_ms(10);

fn line(byte: Duration, reach: Duration) -> Line {
    Line {
        byte,
        preamble: 0,
        gap: 0,
        reach,
    }
}

fn queue(packets: u64, mark_above: Option<u64>) -> [Class; 1] {
    let mark = mark_above.map(|packets| Mark {
        none: packets * PACKET,
        all: packets * PACKET,
        on_arrival: true,
    });
    [Class {
        limit: packets * PACKET,
        mark,
        trim: None,
    }]
}

const ROOMY: [Class; 1] = [Class {
    limit: u64::MAX,
    mark: None,
    trim: None,
}];

type Trace = Vec<(Time, NodeId, Record<Event>)>;

/// one switch. senders on lines of `fast`, each with one flow of `bytes` to the one
/// receiver, whose line is 10 Gb/s behind the queue `bottleneck`
struct Dumbbell {
    network: Network<Tcp>,
    receiver: Address,
    senders: Vec<Address>,
}

fn dumbbell(config: Config, fast: Line, bottleneck: &[Class], reach: Duration) -> Dumbbell {
    let mut network = Network::new(1);
    let switch = network.switch(Duration::ZERO);
    let slow = line(BYTE, reach);
    let receiver = network.host(switch, slow, (bottleneck, &ROOMY), Tcp::new(config));
    let senders = (0..40).map(|_| {
        let host = network.host(switch, fast, (&ROOMY, &ROOMY), Tcp::new(config));
        host.unwrap()
    });
    Dumbbell {
        senders: senders.collect(),
        receiver: receiver.unwrap(),
        network,
    }
}

impl Dumbbell {
    fn flow(&mut self, sender: u32, at: Duration, bytes: u64) {
        let flow = Flow {
            to: self.receiver,
            id: sender,
            bytes,
            entropy: sender,
        };
        let from = self.senders[sender as usize];
        self.network.start(Time::ZERO + at, from, flow).unwrap();
    }

    /// runs to the end. the trace, and the frames the bottleneck dropped
    fn finish(self) -> (Trace, u64, String) {
        let built = self.network.build().unwrap();
        let mut run = Both::with_digest(built.inputs);
        let mut trace = Trace::new();
        run.run(Time::MAX, &mut trace).unwrap();
        let port = &run.node(built.switches[0]).switch().unwrap().ports()[0];
        (
            trace,
            port.counts().dropped,
            run.digest().unwrap().to_string(),
        )
    }
}

fn done(trace: &Trace) -> Vec<(u32, u32, Duration)> {
    let done = trace.iter().filter_map(|(_, _, record)| match record {
        Record::Transport(Event::Done {
            again, waits, took, ..
        }) => Some((*again, *waits, *took)),
        _ => None,
    });
    done.collect()
}

fn cuts(trace: &Trace, why: Cause) -> usize {
    let cut = |record: &&(Time, NodeId, Record<Event>)| matches!(record.2, Record::Transport(Event::Cut { cause, .. }) if cause == why);
    trace.iter().filter(cut).count()
}

#[test]
fn a_window_doubles_every_round_trip() {
    let reach = Duration::from_us(5);
    // a packet out and its acknowledgement back, with nothing in the way
    let trip = DATA * 2 + ACK * 2 + reach * 4;
    let config = Config::new(PATIENCE, None);
    // two segments fit the first window: the second follows the first
    let mut two = dumbbell(config, line(BYTE, reach), &ROOMY, reach);
    two.flow(0, Duration::ZERO, 2 * 1_460);
    assert_eq!(done(&two.finish().0), [(0, 0, trip + DATA)]);
    // 14 are 2, then 4, then 8. the last of the 8 leaves seven packets after the first
    let mut fourteen = dumbbell(config, line(BYTE, reach), &ROOMY, reach);
    fourteen.flow(0, Duration::ZERO, 14 * 1_460);
    let (trace, dropped, _) = fourteen.finish();
    assert_eq!(done(&trace), [(0, 0, trip * 3 + DATA * 7)]);
    assert_eq!((dropped, trace.len()), (0, 1));
    // a last segment of one byte is a frame of 41
    let mut odd = dumbbell(config, line(BYTE, reach), &ROOMY, reach);
    odd.flow(0, Duration::ZERO, 1_461);
    let short = BYTE * 41;
    assert_eq!(done(&odd.finish().0), [(0, 0, trip + short)]);
}

#[test]
fn three_repeats_repair_a_loss_without_waiting() {
    // a sender ten times as fast as the link behind a queue of 20 packets: the
    // window doubles until the queue overflows
    let reach = Duration::from_us(5);
    let fast = line(Duration::from_ps(80), reach);
    let mut network = dumbbell(Config::new(PATIENCE, None), fast, &queue(20, None), reach);
    network.flow(0, Duration::ZERO, 3_000 * 1_460);
    let (trace, dropped, _) = network.finish();
    let [(again, waits, took)] = done(&trace)[..] else {
        panic!("one flow, done once");
    };
    assert!(dropped > 0, "the queue overflowed");
    assert_eq!(
        (u64::from(again), waits),
        (dropped, 0),
        "each lost segment sent again, once"
    );
    assert!(cuts(&trace, Cause::Repeats) >= 1 && cuts(&trace, Cause::Silence) == 0);
    // 3,000 packets take 3.6 ms on the link. the losses cost less than as much again
    assert!(took > DATA * 3_000 && took < DATA * 6_000, "{took}");
}

#[test]
fn a_lost_tail_waits_out_its_patience() {
    // twelve segments at once into a queue of four. the first four pass, and the
    // eleventh as the first leaves: one repeat, too few to show the loss of seven.
    // after the wait it starts again from the fifth, the eleventh included
    let reach = Duration::from_us(5);
    let fast = line(Duration::from_ps(80), reach);
    let config = Config {
        window: 12,
        ..Config::new(PATIENCE, None)
    };
    let mut network = dumbbell(config, fast, &queue(4, None), reach);
    network.flow(0, Duration::ZERO, 12 * 1_460);
    let (trace, dropped, _) = network.finish();
    let [(again, waits, took)] = done(&trace)[..] else {
        panic!("one flow, done once");
    };
    assert_eq!((dropped, again, waits), (7, 8, 1));
    assert_eq!(cuts(&trace, Cause::Silence), 1);
    assert!(
        took > PATIENCE && took < PATIENCE + Duration::from_ms(1),
        "{took}"
    );
}

/// what the bottleneck's queue did from 20 ms to 60 ms, in packets, with `flows`
/// long DCTCP flows over a round trip of 100 us
struct Seen {
    most: u64,
    /// the 1st and the 99th percentile
    swing: u64,
    /// time between two cuts of a flow, in round trips with the queue's own time
    period: f64,
    dropped: u64,
}

fn dctcp(flows: u32) -> Seen {
    // four cables, two packets and two acknowledgements on the wire: 100 us
    let reach = (Duration::from_us(100) - DATA * 2 - ACK * 2).as_ps() / 4;
    let reach = Duration::from_ps(reach);
    let config = Config::new(PATIENCE, Some(4));
    let mut network = dumbbell(config, line(BYTE, reach), &queue(1_000, Some(40)), reach);
    for flow in 0..flows {
        network.flow(flow, Duration::from_us(7 * u64::from(flow)), 1 << 50);
    }
    let built = network.network.build().unwrap();
    let mut run = Sequential::new(built.inputs);
    let (from, to) = (
        Time::ZERO + Duration::from_ms(20),
        Time::ZERO + Duration::from_ms(60),
    );
    run.run(from, &mut ()).unwrap();
    let (mut samples, mut trace, mut now) = (Vec::new(), Trace::new(), from);
    while now < to {
        now = now + DATA;
        run.run(now, &mut trace).unwrap();
        let switch: &Device<Tcp> = run.node(built.switches[0]);
        samples.push(switch.switch().unwrap().ports()[0].backlog() / PACKET);
    }
    let port = &run.node(built.switches[0]).switch().unwrap().ports()[0];
    samples.sort_unstable();
    let mean = samples.iter().sum::<u64>() as f64 / samples.len() as f64;
    let trip = 100.0 + mean * DATA.as_ps() as f64 / 1e6;
    let between = (to - from).as_ps() as f64 / 1e6 * f64::from(flows);
    Seen {
        most: samples[samples.len() - 1],
        swing: samples[samples.len() * 99 / 100] - samples[samples.len() / 100],
        period: between / cuts(&trace, Cause::Marks) as f64 / trip,
        dropped: port.counts().dropped,
    }
}

/// Alizadeh et al., SIGCOMM 2010, Section 3.3: with N flows, a threshold of K packets and
/// C x RTT packets in a round trip, the queue peaks at K + N, swings by
/// sqrt(2N(C x RTT + K)) / 2 and repeats every sqrt(2(C x RTT + K) / N) / 2 round trips
#[test]
fn the_queue_of_dctcp_follows_its_analysis() {
    let pipe = 100e-6 * 10e9 / (8.0 * PACKET as f64) + 40.0;
    for flows in [2u32, 10] {
        let seen = dctcp(flows);
        let swing = 0.5 * (2.0 * f64::from(flows) * pipe).sqrt();
        let period = 0.5 * (2.0 * pipe / f64::from(flows)).sqrt();
        assert_eq!(seen.dropped, 0);
        assert!(
            seen.most.abs_diff(40 + u64::from(flows)) <= 1,
            "{}",
            seen.most
        );
        assert!(
            (seen.swing as f64 / swing - 1.0).abs() < 0.25,
            "{} {swing}",
            seen.swing
        );
        assert!(
            (seen.period / period - 1.0).abs() < 0.05,
            "{} {period}",
            seen.period
        );
    }
}

#[test]
fn a_run_repeats_on_every_executor() {
    // marks, losses and a wait in one run: three flows through a queue of 30 that marks above 10
    let run = |patience| {
        let reach = Duration::from_us(5);
        let fast = line(Duration::from_ps(80), reach);
        let config = Config {
            window: 12,
            ..Config::new(patience, Some(4))
        };
        let mut network = dumbbell(config, fast, &queue(30, Some(10)), reach);
        for flow in 0..3 {
            network.flow(flow, Duration::from_us(u64::from(flow)), 400 * 1_460);
        }
        let (trace, dropped, digest) = network.finish();
        assert_eq!(done(&trace).len(), 3);
        (dropped, cuts(&trace, Cause::Marks), digest)
    };
    let (dropped, marks, digest) = run(PATIENCE);
    assert!(dropped > 0 && marks > 0, "{dropped} {marks}");
    assert_eq!(run(PATIENCE).2, digest);
    assert_ne!(run(PATIENCE * 2).2, digest);
    assert_eq!(digest, "56dad9c98af5b4bc");
}

/// when each cut of `flow` came, and why
fn causes(trace: &Trace, flow: u32) -> Vec<(Time, Cause)> {
    let cut = |(time, _, record): &(Time, NodeId, Record<Event>)| match record {
        Record::Transport(Event::Cut {
            flow: of, cause, ..
        }) if *of == flow => Some((*time, *cause)),
        _ => None,
    };
    trace.iter().filter_map(cut).collect()
}

#[test]
fn a_second_wait_counts_from_the_last_answer() {
    // six segments into a queue of one: of two segments sent together the second is lost.
    // 0 passes and 1 is lost, 2 passes and 3 is lost: one repeat, then the wait. 1 again
    // repairs through 2. then 3 passes and 4 is lost, 5 passes: one repeat, and a second wait
    let reach = Duration::from_us(5);
    let fast = line(Duration::from_ps(80), reach);
    let mut network = dumbbell(Config::new(PATIENCE, None), fast, &queue(1, None), reach);
    network.flow(0, Duration::ZERO, 6 * 1_460);
    let (trace, dropped, _) = network.finish();
    // a packet out and its acknowledgement back: fast line, slow line, and back
    let trip = Duration::from_ps(80 * 1_500) + DATA + ACK + Duration::from_ps(80 * 40) + reach * 4;
    // the first wait starts at the answer to segment 0. the second starts at the answer to
    // segment 3, two trips after the first ended, and is as long: an answer undoes the doubling
    let first = Time::ZERO + trip + PATIENCE;
    let second = first + trip * 2 + PATIENCE;
    assert_eq!(
        causes(&trace, 0),
        [(first, Cause::Silence), (second, Cause::Silence)]
    );
    assert_eq!(done(&trace), [(3, 2, second + trip - Time::ZERO)]);
    assert_eq!(dropped, 3);
}

#[test]
fn a_wait_sends_again_only_what_is_missing() {
    // ten segments at twice the speed of the link into a queue of four: 7 and 9 are lost,
    // and 8 arrives. after the wait 7 goes again, its answer covers 8, and 9 follows
    let reach = Duration::from_us(5);
    let fast = line(Duration::from_ps(400), reach);
    let config = Config {
        window: 10,
        ..Config::new(PATIENCE, None)
    };
    let mut network = dumbbell(config, fast, &queue(4, None), reach);
    network.flow(0, Duration::ZERO, 10 * 1_460);
    let (trace, dropped, _) = network.finish();
    let [(again, waits, _)] = done(&trace)[..] else {
        panic!("one flow, done once");
    };
    assert_eq!((dropped, again, waits), (2, 2, 1));
}

#[test]
fn patience_doubles_while_nothing_answers() {
    let reach = Duration::from_us(5);
    let mut network = dumbbell(
        Config::new(PATIENCE, None),
        line(BYTE, reach),
        &ROOMY,
        reach,
    );
    let nowhere = Address {
        switch: 0,
        port: 99,
    };
    let flow = Flow {
        to: nowhere,
        id: 0,
        bytes: 1_460,
        entropy: 0,
    };
    network
        .network
        .start(Time::ZERO, network.senders[0], flow)
        .unwrap();
    let mut run = Both::new(network.network.build().unwrap().inputs);
    let mut trace = Trace::new();
    run.run(Time::ZERO + Duration::from_ms(100), &mut trace)
        .unwrap();
    let at = |ms| (Time::ZERO + Duration::from_ms(ms), Cause::Silence);
    assert_eq!(causes(&trace, 0), [at(10), at(30), at(70)]);
}

#[test]
fn repeats_after_a_wait_do_not_cut() {
    // RFC 6582: after a wait in vain, three repeats start no repair until all that was sent
    // before the wait is acknowledged. two flows of 20 segments into a queue of two: flow 1
    // waits, gets its three repeats 88 us later, and has to wait again
    let reach = Duration::from_us(5);
    let fast = line(Duration::from_ps(80), reach);
    let config = Config {
        window: 12,
        ..Config::new(PATIENCE, None)
    };
    let mut network = dumbbell(config, fast, &queue(2, None), reach);
    network.flow(0, Duration::ZERO, 20 * 1_460);
    network.flow(1, Duration::ZERO, 20 * 1_460);
    let (trace, _, _) = network.finish();
    let why: Vec<Cause> = causes(&trace, 1).iter().map(|(_, cause)| *cause).collect();
    assert_eq!(why, [Cause::Silence, Cause::Silence, Cause::Repeats]);
    assert_eq!(causes(&trace, 0).len(), 1);
}
