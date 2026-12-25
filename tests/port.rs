//! a port alone, against arithmetic that reads the whole schedule of its link ahead

mod common;

use common::Both;
use margay::kernel::{Duration, Inputs, Node, NodeId, Outbox, Source, Time};
use margay::model::{
    Address, Class, Ecn, Frame, Line, Loss, Port, Random, Record, Signal, WhileDown,
};

type Event = Signal<(), (), ()>;

/// 800 Gb/s
const LINE: Line = Line {
    byte: Duration::from_ps(10),
    preamble: 8,
    gap: 12,
    reach: Duration::from_ns(10),
    loss: Loss::None,
};
const ROOM: Class = Class {
    limit: 1 << 40,
    mark: None,
    trim: None,
};

/// a port, and the far end of its line, which writes down each frame as its last bit comes
#[derive(Clone)]
enum End {
    Near(Port<()>),
    Far,
}

impl Node for End {
    type Message = Event;
    type Record = Record<u32>;

    fn handle(&mut self, now: Time, _: Source, event: Event, out: &mut Outbox<Event, Record<u32>>) {
        match (self, event) {
            (End::Near(port), Signal::Frame(frame)) => {
                port.offer(now, frame, out);
            }
            (End::Near(port), Signal::Free(_)) => {
                port.free(now, out);
            }
            (End::Near(port), Signal::Down { until, frames, .. }) => {
                port.down(now, (until, frames), out);
            }
            (End::Far, Signal::Frame(frame)) => out.record(|| Record::Transport(frame.from.port)),
            _ => {}
        }
    }
}

/// what a port did: the frames whose last bit reached the far end and the frames it
/// dropped, each with its time and its number
#[derive(PartialEq, Debug)]
struct Seen {
    arrived: Vec<(u64, u32)>,
    dropped: Vec<(u64, u32)>,
}

/// a frame given to the port
struct Given {
    at: u64,
    bytes: u32,
}

/// a word about the link: down until then, or up
struct Word {
    at: u64,
    until: u64,
    frames: WhileDown,
}

/// frames at even times, a few thousand bytes of them waiting at the busiest, and words at
/// odd times: up at once, down for about a frame, or down for a hundred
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
        let frames = [WhileDown::Hold, WhileDown::Drop][dice.below(2) as usize];
        Word { at, until, frames }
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

/// a frame given while the link is down under a word that drops is dropped. the others
/// leave in the order given, each at the first moment the link is up once it is given and
/// the frame before it has left
fn expected(given: &[Given], words: &[Word]) -> Seen {
    let (mut arrived, mut dropped, mut free) = (Vec::new(), Vec::new(), 0);
    for (number, frame) in (0..).zip(given) {
        let drops = said(words, frame.at).is_some_and(|last| {
            words[last].frames == WhileDown::Drop && frame.at < words[last].until
        });
        if drops {
            dropped.push((frame.at, number));
            continue;
        }
        let sent = up_from(words, frame.at.max(free));
        let last_bit = sent + 10 * u64::from(8 + frame.bytes);
        free = last_bit + 10 * 12;
        arrived.push((last_bit + 10_000, number));
    }
    Seen { arrived, dropped }
}

fn run(given: &[Given], words: &[Word]) -> Seen {
    let mut inputs = Inputs::new();
    let port = Port::new(0, LINE, &[ROOM], Random::new(0, 0, 0));
    let near = inputs.node(End::Near(port)).unwrap();
    let far = inputs.node(End::Far).unwrap();
    inputs.edge(near, far, LINE.reach).unwrap();
    for (number, frame) in (0..).zip(given) {
        let (to, from) = (
            Address { switch: 0, port: 0 },
            Address {
                switch: 0,
                port: number,
            },
        );
        let frame = Frame {
            to,
            from,
            bytes: frame.bytes,
            entropy: 0,
            class: 0,
            ecn: Ecn::No,
            trimmable: false,
            trimmed: false,
            header: (),
        };
        let at = Time::from_ps(given[number as usize].at);
        inputs.event(at, near, Signal::Frame(frame)).unwrap();
    }
    for word in words {
        let down = Signal::Down {
            port: 0,
            until: Time::from_ps(word.until),
            frames: word.frames,
        };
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
            Record::Dropped { from, .. } => dropped.push((time.as_ps(), from.port)),
            other => panic!("{other:?}"),
        }
    }
    Seen { arrived, dropped }
}

/// words that lengthen a down time, cut it short, end it at once and change what happens
/// to frames, in any order, while frames wait and while none does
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
