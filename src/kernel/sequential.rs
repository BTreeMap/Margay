//! the definition of a run: one queue of events, the least first. what `Parallel` is
//! tested against, and slower

use super::checksum::{Checksum, Checksums};
use super::error::Violation;
use super::events::{Events, Payload, Queue, Wires};
use super::inputs::Inputs;
use super::node::{Incoming, Node, NodeId, Outbox, OutboxOf, rank};
use super::time::Time;
use super::trace::Sink;
use std::vec::IntoIter;

/// delivers events one at a time, in order of time, node, source, sending
pub struct Sequential<N: Node> {
    nodes: Vec<N>,
    out: OutboxOf<N>,
    /// input events not yet delivered
    inputs: IntoIter<(u64, u32, N::Input)>,
    checksums: Option<Checksums>,
    now: u64,
    delivered: u64,
    stopped: Option<Violation>,
}

impl<N: Node> Sequential<N> {
    pub fn new(inputs: Inputs<N>) -> Sequential<N> {
        Sequential::start(inputs, false)
    }

    pub fn with_checksum(inputs: Inputs<N>) -> Sequential<N> {
        Sequential::start(inputs, true)
    }

    fn start(inputs: Inputs<N>, checksum: bool) -> Sequential<N> {
        let sealed = inputs.seal();
        let nodes = sealed.nodes.len() as u32;
        let mut wires = Wires::new((0..nodes).map(|node| (0, node)).collect());
        for node in 0..sealed.nodes.len() as u32 {
            wires.node(sealed.from(node));
        }
        Sequential {
            checksums: checksum.then(|| Checksums::new(sealed.nodes.len())),
            nodes: sealed.nodes,
            out: Outbox::new(wires, Events::Queue(Queue::new())),
            inputs: sealed.events.into_iter(),
            now: 0,
            delivered: 0,
            stopped: None,
        }
    }

    /// delivers every event up to and including `until`
    pub fn run(&mut self, until: Time, sink: &mut impl Sink<N::Record>) -> Result<(), Violation> {
        self.out.recording = sink.keeps();
        while self.stopped.is_none() {
            let Some((time, node, input)) = self.least().filter(|least| least.0 <= until.as_ps())
            else {
                break;
            };
            self.deliver(time, node, input);
            for (time, node, record) in self.out.records.drain(..) {
                sink.record(Time::from_ps(time), node, record);
            }
        }
        self.stopped.map_or(Ok(()), Err)
    }

    /// time and node of the next event, and whether it is an input event, which come first
    fn least(&self) -> Option<(u64, u32, bool)> {
        let Events::Queue(queue) = &self.out.events else {
            unreachable!("made with a queue");
        };
        let input = self.inputs.as_slice().first();
        let input = input.map(|(time, node, _)| (*time, *node, true));
        let other = queue.peek().map(|(time, node)| (time, node, false));
        let first = |event: &(u64, u32, bool)| (event.0, event.1, !event.2);
        input.into_iter().chain(other).min_by_key(first)
    }

    fn deliver(&mut self, time: u64, node: u32, input: bool) {
        let now = Time::from_ps(time);
        self.now = time;
        self.delivered += 1;
        self.out.begin(time, NodeId(node), node);
        let (state, out) = (&mut self.nodes[node as usize], &mut self.out);
        let mut hash = |rank, event: &dyn Fn(&mut Checksums, u32)| {
            if let Some(checksums) = &mut self.checksums {
                event(checksums, rank);
            }
        };
        let at = node as usize;
        if input {
            let (.., input) = self.inputs.next().expect("peeked");
            hash(rank::INPUT, &|sums, rank| {
                sums.event(at, time, rank, &input)
            });
            state.input(now, input, out);
        } else {
            let Events::Queue(queue) = &mut out.events else {
                unreachable!("made with a queue");
            };
            let event = queue.pop().expect("peeked");
            match event.payload {
                Payload::Message(message) => {
                    hash(event.rank, &|sums, rank| {
                        sums.event(at, time, rank, &message)
                    });
                    state.message(now, Incoming(event.rank - rank::EDGES), message, out);
                }
                Payload::Timer(timer) => {
                    hash(event.rank, &|sums, rank| sums.event(at, time, rank, &timer));
                    state.timer(now, timer, out);
                }
            }
        }
        if let Some(rule) = self.out.broken {
            let node = NodeId(node);
            self.out.records.clear();
            self.stopped = Some(Violation {
                time: now,
                node,
                rule,
            });
        }
    }

    /// time of the last event delivered
    pub fn now(&self) -> Time {
        Time::from_ps(self.now)
    }

    /// time of the next event
    pub fn next(&self) -> Option<Time> {
        self.least().map(|(time, ..)| Time::from_ps(time))
    }

    pub fn delivered(&self) -> u64 {
        self.delivered
    }

    pub fn node(&self, id: NodeId) -> &N {
        &self.nodes[id.0 as usize]
    }

    /// in the order added
    pub fn nodes(&self) -> impl Iterator<Item = &N> {
        self.nodes.iter()
    }

    /// `None` unless made by `with_checksum`
    pub fn checksum(&self) -> Option<Checksum> {
        let checksums = self.checksums.as_ref()?;
        Some(Checksums::total(checksums.chains().iter().copied()))
    }
}
