//! a port alone, against arithmetic that reads the whole schedule of its link ahead

mod common;

use common::Both;
use margay::kernel::{Duration, InEdge, Inputs, Node, NodeId, Outbox, Time};
use margay::model::presets::ieee_802_3dj_2026::ethernet;
use margay::model::{
    Address, Ecn, Frame, Link, Loss, MarkAt, Marking, Outage, Packet, Port, Queue, Random, Record,
    Timer, Trim, Trimming, WhileDown,
};
use std::num::NonZeroU32;

/// 800 Gb/s
const LINK: Link = ethernet(800, Duration::from_ns(10));
const ROOM: Queue = Queue::new(1 << 40);

/// added to the number of a packet that arrives trimmed, or with CE
const TRIMMED: u32 = 1_000;
const TRIMMED_LAST_HOP: u32 = 2_000;
const MARKED: u32 = 4_000;

/// a port, and the far end of its link, which writes down each packet as its last bit comes
#[derive(Clone)]
enum End {
    Near(Port<()>),
    Far,
}

type Out = Outbox<Frame<()>, Timer<()>, Record<u32>>;

/// given to the near end
#[derive(Clone, Hash)]
enum Told {
    Send(Packet<()>),
    Down(Outage),
}

impl Node for End {
    type Message = Frame<()>;
    type Timer = Timer<()>;
    type Input = Told;
    type Record = Record<u32>;

    fn message(&mut self, _: Time, _: InEdge, frame: Frame<()>, out: &mut Out) {
        let Frame::Packet(packet) = frame else {
            return;
        };
        let trimmed = match packet.trim {
            Trim::Never | Trim::Trimmable => 0,
            Trim::Trimmed => TRIMMED,
            Trim::TrimmedLastHop => TRIMMED_LAST_HOP,
        };
        let marked = if packet.ecn == Ecn::Ce { MARKED } else { 0 };
        out.record(|| Record::Transport(packet.src.port + trimmed + marked));
    }

    fn timer(&mut self, now: Time, _: Timer<()>, out: &mut Out) {
        if let End::Near(port) = self {
            port.tx_done(now, out);
        }
    }

    fn input(&mut self, now: Time, told: Told, out: &mut Out) {
        match (self, told) {
            (End::Near(port), Told::Send(packet)) => {
                port.enqueue(now, packet, out);
            }
            (End::Near(port), Told::Down(outage)) => {
                port.link_down(now, outage, out);
            }
            (End::Far, _) => {}
        }
    }
}

/// what a port did: the packets whose last bit reached the far end and the packets it
/// dropped, each with its time and its number
#[derive(PartialEq, Debug)]
struct Seen {
    arrived: Vec<(u64, u32)>,
    dropped: Vec<(u64, u32)>,
}

/// a packet given to the port
struct Given {
    at: u64,
    bytes: u32,
}

/// a word about the link: down until then, or up
struct Word {
    at: u64,
    until: u64,
    /// none: the cable is cut
    packets: Option<WhileDown>,
}

impl Word {
    fn outage(&self) -> Outage {
        let until = Time::from_ps(self.until);
        match self.packets {
            Some(packets) => Outage::Disabled { until, packets },
            None => Outage::CableCut { until },
        }
    }
}

/// packets at even times, a few thousand bytes of them waiting at the busiest, and words at
/// odd times: up at once, down for about a packet, or down for a hundred. one in five is a cut
fn schedule(seed: u64) -> (Vec<Given>, Vec<Word>) {
    let (mut dice, mut at) = (Random::new(seed, 0, 1), 0);
    let given = (0..400).map(|_| {
        at += 2 * dice.below(10_000);
        let bytes = 64 + dice.below(1_437) as u32;
        Given { at, bytes }
    });
    let given: Vec<Given> = given.collect();
    let mut at = 1;
    let words = (0..80).map(|_| {
        at += 2 + 2 * dice.below(50_000);
        let until = at + [0, dice.below(20_000), dice.below(1_000_000)][dice.below(3) as usize];
        let packets = match dice.below(5) {
            0 | 1 => Some(WhileDown::Hold),
            2 | 3 => Some(WhileDown::Drop),
            _ => None,
        };
        Word { at, until, packets }
    });
    (given, words.collect())
}

/// what becomes of a packet that comes at `time`: it is lost while any cut lasts, or else as
/// the last word before that is no cut has it. none: the link is up
fn state(words: &[Word], time: u64) -> Option<WhileDown> {
    let said = || words.iter().take_while(|word| word.at <= time);
    if said().any(|word| word.packets.is_none() && time < word.until) {
        return Some(WhileDown::Drop);
    }
    let last = said().filter(|word| word.packets.is_some()).last()?;
    last.packets.filter(|_| time < last.until)
}

/// the first moment from `time` on at which the link is up. a word counts from its own
/// moment, where it comes before the port's timer
fn up_from(words: &[Word], time: u64) -> u64 {
    let changes = words.iter().flat_map(|word| [word.at, word.until]);
    let mut changes: Vec<u64> = changes.filter(|at| *at > time).chain([time]).collect();
    changes.sort_unstable();
    let is_up = |at: &u64| state(words, *at).is_none();
    changes
        .into_iter()
        .find(is_up)
        .expect("no outage is for good")
}

/// an outage that drops takes the packets that wait as it begins, and those given while it
/// lasts. the others leave in the order given, each at the first moment the link is up once it
/// is given and the packet before it has left
fn expected(given: &[Given], words: &[Word]) -> Seen {
    let (mut arrived, mut dropped, mut free) = (Vec::new(), Vec::new(), 0);
    for (number, packet) in (0..).zip(given) {
        let sent = up_from(words, packet.at.max(free));
        let takes = |word: &&Word| word.packets != Some(WhileDown::Hold) && word.at < word.until;
        let while_it_waits = |word: &&Word| packet.at < word.at && word.at <= sent;
        let taken = match state(words, packet.at) {
            Some(WhileDown::Drop) => Some(packet.at),
            _ => (words.iter().filter(takes).find(while_it_waits)).map(|word| word.at),
        };
        if let Some(at) = taken {
            dropped.push((at, number));
            continue;
        }
        let last_bit = sent + 10 * u64::from(8 + packet.bytes);
        free = last_bit + 10 * 12;
        arrived.push((last_bit + 10_000, number));
    }
    dropped.sort_unstable();
    Seen { arrived, dropped }
}

fn run(given: &[Given], words: &[Word]) -> Seen {
    let mut inputs = Inputs::new();
    let port = Port::new(0, LINK, &[ROOM], Random::new(0, 0, 0));
    let near = inputs.node(End::Near(port)).unwrap();
    let far = inputs.node(End::Far).unwrap();
    inputs.edge(near, far, LINK.delay).unwrap();
    for (number, packet) in (0..).zip(given) {
        let (to, from) = (
            Address { switch: 0, port: 0 },
            Address {
                switch: 0,
                port: number,
            },
        );
        let packet = Packet {
            dst: to,
            src: from,
            bytes: packet.bytes,
            entropy: 0,
            rank: 0,
            class: 0,
            ecn: Ecn::NotEct,
            trim: Trim::Never,
            header: (),
        };
        let at = Time::from_ps(given[number as usize].at);
        inputs.event(at, near, Told::Send(packet)).unwrap();
    }
    for word in words {
        let down = Told::Down(word.outage());
        inputs.event(Time::from_ps(word.at), near, down).unwrap();
    }
    let mut trace: Vec<(Time, NodeId, Record<u32>)> = Vec::new();
    Both::with_checksum(inputs)
        .run(Time::MAX, &mut trace)
        .unwrap();
    let (mut arrived, mut dropped) = (Vec::new(), Vec::new());
    for (time, _, record) in trace {
        match record {
            Record::Transport(number) => arrived.push((time.as_ps(), number)),
            Record::Loss(Loss::Dropped { src: from, .. }) => {
                dropped.push((time.as_ps(), from.port))
            }
            other => panic!("{other:?}"),
        }
    }
    Seen { arrived, dropped }
}

/// words that lengthen a down time, cut it short, end it at once and change what happens
/// to packets, and cuts of the cable, in any order, while packets wait and while none does
#[test]
fn a_port_sends_when_its_link_is_up_and_its_wire_free() {
    for seed in 0..200 {
        let (given, words) = schedule(seed);
        let expected = expected(&given, &words);
        let enough = expected.dropped.len() > 100 && expected.arrived.len() > 10;
        assert!(enough, "seed {seed}");
        assert!(run(&given, &words) == expected, "seed {seed}");
    }
}

/// with no word about its link, a port is the queue it was
#[test]
fn a_port_whose_link_stays_up_sends_when_its_wire_is_free() {
    let (given, _) = schedule(0);
    let expected = expected(&given, &[]);
    assert_eq!((expected.arrived.len(), expected.dropped.len()), (400, 0));
    assert!(run(&given, &[]) == expected);
}

/// two packets of 1,000 bytes at once into a queue of class 1. what the far end reads in
/// each
fn two_at_once(port: impl Fn(Port<()>) -> Port<()>, data: Queue) -> Vec<u32> {
    let made = port(Port::new(0, LINK, &[ROOM, data], Random::new(0, 0, 0)));
    all_at_once(made, &[(1, 1_000); 2])
}

/// what the far end reads in packets of these classes and sizes, given at once
fn all_at_once(port: Port<()>, packets: &[(u8, u32)]) -> Vec<u32> {
    let mut inputs = Inputs::new();
    let near = inputs.node(End::Near(port)).unwrap();
    let far = inputs.node(End::Far).unwrap();
    inputs.edge(near, far, LINK.delay).unwrap();
    for (number, (class, bytes)) in (0..).zip(packets) {
        let packet = Packet {
            dst: Address { switch: 0, port: 0 },
            src: Address {
                switch: 0,
                port: number,
            },
            bytes: *bytes,
            entropy: 0,
            rank: 0,
            class: *class,
            ecn: Ecn::Ect,
            trim: Trim::Trimmable,
            header: (),
        };
        inputs.event(Time::ZERO, near, Told::Send(packet)).unwrap();
    }
    let mut trace: Vec<(Time, NodeId, Record<u32>)> = Vec::new();
    Both::with_checksum(inputs)
        .run(Time::MAX, &mut trace)
        .unwrap();
    let arrived = |(_, _, record)| match record {
        Record::Transport(number) => Some(number),
        _ => None,
    };
    trace.into_iter().filter_map(arrived).collect()
}

/// classes 1 and 2 take turns, with three packets a turn and with one. class 0 goes before
/// them and class 3 after. the port is idle when the first packet comes, and sends it
#[test]
fn classes_with_a_quantum_take_turns() {
    let quantum = |bytes| Queue {
        quantum: NonZeroU32::new(bytes),
        ..ROOM
    };
    let queues = [ROOM, quantum(3_000), quantum(1_000), ROOM];
    let port = Port::new(0, LINK, &queues, Random::new(0, 0, 0));
    let given: Vec<_> = (0..40).flat_map(|_| [3, 2, 1, 0]).collect();
    let packets: Vec<_> = given.iter().map(|class| (*class, 1_000)).collect();
    let sent = all_at_once(port, &packets);
    let classes: Vec<u8> = (sent.iter().map(|number| given[*number as usize])).collect();
    let turns = [[1, 1, 1, 2]; 13].concat();
    let expected = [&[3][..], &[0; 40], &turns, &[1], &[2; 27], &[3; 39]];
    assert_eq!(classes, expected.concat());
}

/// UE 1.1, 3.6.4.4: a packet trimmed by the port that faces its host says so, if the
/// queue is set to say it. a port that faces a switch never does
#[test]
fn a_trim_at_the_last_hop_is_told_apart() {
    // room for one: the second is cut to 64 bytes and follows in class 0
    let trimming = |last_hop| Queue {
        trimming: Some(Trimming {
            bytes: 64,
            class: 0,
            newest: false,
            last_hop,
        }),
        ..Queue::new(1_000)
    };
    let to_host = two_at_once(Port::facing_host, trimming(true));
    assert_eq!(to_host, [0, 1 + TRIMMED_LAST_HOP]);
    let untold = two_at_once(Port::facing_host, trimming(false));
    assert_eq!(untold, [0, 1 + TRIMMED]);
    assert_eq!(two_at_once(|port| port, trimming(true)), [0, 1 + TRIMMED]);
}

/// the second finds the first and is marked. the port that faces a host leaves it as it
/// is, if the queue is set so
#[test]
fn marks_can_stop_before_the_last_hop() {
    let marking = |last_hop| Queue {
        marking: Some(Marking {
            kmin: 0,
            kmax: 0,
            pmax: Marking::ALWAYS,
            at: MarkAt::Enqueue,
            last_hop,
        }),
        ..ROOM
    };
    assert_eq!(two_at_once(|port| port, marking(false)), [0, 1 + MARKED]);
    let to_host = |last_hop| two_at_once(Port::facing_host, marking(last_hop));
    assert_eq!(to_host(true), [0, 1 + MARKED]);
    assert_eq!(to_host(false), [0, 1]);
}

/// one packet of class 1 on the wire and two in the queue, and then one of class 0. it finds
/// nothing in its class, and 3,000 bytes at the port
#[test]
fn marks_can_count_all_classes_of_a_port() {
    let sent = |at| {
        let queue = Queue {
            marking: Some(Marking {
                kmin: 2_999,
                kmax: 2_999,
                pmax: Marking::ALWAYS,
                at,
                last_hop: true,
            }),
            ..ROOM
        };
        let port = Port::new(0, LINK, &[queue; 2], Random::new(0, 0, 0));
        all_at_once(port, &[(1, 1_000), (1, 1_000), (1, 1_000), (0, 1_000)])
    };
    assert_eq!(sent(MarkAt::Enqueue), [0, 3, 1, 2]);
    assert_eq!(sent(MarkAt::Port), [0, 3 + MARKED, 1, 2]);
}
