//! a port alone, against arithmetic that reads the whole schedule of its link ahead

mod common;

use common::Both;
use margay::kernel::{Duration, Incoming, Inputs, Node, NodeId, Outbox, Time};
use margay::model::{
    Address, Ecn, Fault, Link, Loss, Packet, Port, Queue, Random, Record, Speed, Timer, WhileDown,
};

/// 800 Gb/s
const LINK: Link = Link {
    speed: Speed::gbps(800),
    preamble: 8,
    ifg: 12,
    delay: Duration::from_ns(10),
    loss: Loss::None,
};
const ROOM: Queue = Queue {
    size: 1 << 40,
    marking: None,
    trim: None,
};

/// a port, and the far end of its link, which writes down each packet as its last bit comes
#[derive(Clone)]
enum End {
    Near(Port<()>),
    Far,
}

type Out = Outbox<Packet<()>, Timer<()>, Record<u32>>;

/// given to the near end
#[derive(Clone, Hash)]
enum Told {
    Send(Packet<()>),
    Down(Time, WhileDown),
}

impl Node for End {
    type Message = Packet<()>;
    type Timer = Timer<()>;
    type Input = Told;
    type Record = Record<u32>;

    fn message(&mut self, _: Time, _: Incoming, packet: Packet<()>, out: &mut Out) {
        out.record(|| Record::Transport(packet.src.port));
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
            (End::Near(port), Told::Down(until, packets)) => {
                port.link_down(now, (until, packets), out);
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
    packets: WhileDown,
}

/// packets at even times, a few thousand bytes of them waiting at the busiest, and words at
/// odd times: up at once, down for about a packet, or down for a hundred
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
        at += 2 * dice.below(50_000);
        let until = at + [0, dice.below(20_000), dice.below(1_000_000)][dice.below(3) as usize];
        let packets = [WhileDown::Hold, WhileDown::Drop][dice.below(2) as usize];
        Word { at, until, packets }
    });
    (given, words.collect())
}

/// the last word at or before `time`
fn said(words: &[Word], time: u64) -> Option<usize> {
    words.iter().rposition(|word| word.at <= time)
}

/// the first moment from `time` on at which the link is up. a word counts from its own
/// moment, where it comes before the port's timer and, if it is not the last word of that
/// moment, before the next
fn up_from(words: &[Word], mut time: u64) -> u64 {
    let mut last = said(words, time);
    while let Some(word) = last.filter(|last| time < words[*last].until) {
        match words.get(word + 1) {
            Some(next) if next.at <= words[word].until => (time, last) = (next.at, Some(word + 1)),
            _ => return words[word].until,
        }
    }
    time
}

/// a packet given while the link is down under a word that drops is dropped. the others
/// leave in the order given, each at the first moment the link is up once it is given and
/// the packet before it has left
fn expected(given: &[Given], words: &[Word]) -> Seen {
    let (mut arrived, mut dropped, mut free) = (Vec::new(), Vec::new(), 0);
    for (number, packet) in (0..).zip(given) {
        let drops = said(words, packet.at).is_some_and(|last| {
            words[last].packets == WhileDown::Drop && packet.at < words[last].until
        });
        if drops {
            dropped.push((packet.at, number));
            continue;
        }
        let sent = up_from(words, packet.at.max(free));
        let last_bit = sent + 10 * u64::from(8 + packet.bytes);
        free = last_bit + 10 * 12;
        arrived.push((last_bit + 10_000, number));
    }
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
            class: 0,
            ecn: Ecn::NotEct,
            trimmable: false,
            trimmed: false,
            header: (),
        };
        let at = Time::from_ps(given[number as usize].at);
        inputs.event(at, near, Told::Send(packet)).unwrap();
    }
    for word in words {
        let down = Told::Down(Time::from_ps(word.until), word.packets);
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
            Record::Fault(Fault::Dropped { src: from, .. }) => {
                dropped.push((time.as_ps(), from.port))
            }
            other => panic!("{other:?}"),
        }
    }
    Seen { arrived, dropped }
}

/// words that lengthen a down time, cut it short, end it at once and change what happens
/// to packets, in any order, while packets wait and while none does
#[test]
fn a_port_sends_when_its_link_is_up_and_its_wire_free() {
    for seed in 0..200 {
        let (given, words) = schedule(seed);
        let expected = expected(&given, &words);
        let enough = expected.dropped.len() > 10 && expected.arrived.len() > 100;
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
