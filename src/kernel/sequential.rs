//! the definition of a run: one queue of events, the least first. what `Parallel` is
//! tested against, and slower

use super::checksum::{Checksum, Checksums};
use super::error::{InputError, Violation};
use super::events::{Edges, Events, Queue, Source};
use super::inputs::{Inputs, instant};
use super::node::{InEdge, Node, NodeId, Outbox, OutboxOf, rank};
use super::time::Time;
use super::trace::Sink;
use std::collections::VecDeque;

/// delivers events one at a time, in order of time, node, source, sending
pub struct Sequential<N: Node> {
    nodes: Vec<N>,
    out: OutboxOf<N>,
    /// input events not yet delivered, in order of time and node
    inputs: VecDeque<(u64, u32, N::Input)>,
    checksums: Option<Checksums>,
    now: u64,
    events: u64,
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
        let mut edges = Edges::new((0..nodes).map(|node| (0, node)).collect());
        for node in 0..sealed.nodes.len() as u32 {
            edges.node(sealed.from(node));
        }
        Sequential {
            checksums: checksum.then(|| Checksums::new(sealed.nodes.len())),
            nodes: sealed.nodes,
            out: Outbox::new(edges, Events::Queue(Queue::new())),
            inputs: sealed.events.into(),
            now: 0,
            events: 0,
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
        let input = self.inputs.front();
        let input = input.map(|(time, node, _)| (*time, *node, true));
        let other = queue.peek().map(|(time, node)| (time, node, false));
        let first = |event: &(u64, u32, bool)| (event.0, event.1, !event.2);
        input.into_iter().chain(other).min_by_key(first)
    }

    fn deliver(&mut self, time: u64, node: u32, input: bool) {
        let now = Time::from_ps(time);
        self.now = time;
        self.events += 1;
        self.out.begin(time, NodeId(node), node);
        let (state, out) = (&mut self.nodes[node as usize], &mut self.out);
        let mut hash = |rank, event: &dyn Fn(&mut Checksums, u32)| {
            if let Some(checksums) = &mut self.checksums {
                event(checksums, rank);
            }
        };
        let at = node as usize;
        if input {
            let (.., input) = self.inputs.pop_front().expect("peeked");
            hash(rank::INPUT, &|sums, rank| {
                sums.event(at, time, rank, &input)
            });
            state.input(now, input, out);
        } else {
            let Events::Queue(queue) = &mut out.events else {
                unreachable!("made with a queue");
            };
            let event = queue.pop().expect("peeked");
            match event.source {
                Source::Message(message) => {
                    hash(event.rank, &|sums, rank| {
                        sums.event(at, time, rank, &message)
                    });
                    state.message(now, InEdge(event.rank - rank::EDGES), message, out);
                }
                Source::Timer(timer) => {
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

    /// one more input event, later than all that has happened. the same as if it had been
    /// given at the start, after the others of its node at that time
    pub fn event(&mut self, time: Time, node: NodeId, input: N::Input) -> Result<(), InputError> {
        if node.0 as usize >= self.nodes.len() {
            return Err(InputError::NoSuchNode(node));
        }
        if self.events > 0 && time <= self.now() {
            return Err(InputError::Past(time));
        }
        let key = (instant(time)?, node.0);
        let at = (self.inputs).partition_point(|(time, node, _)| (*time, *node) <= key);
        self.inputs.insert(at, (key.0, key.1, input));
        Ok(())
    }

    /// time of the last event delivered
    pub fn now(&self) -> Time {
        Time::from_ps(self.now)
    }

    /// time of the next event
    pub fn next_event(&self) -> Option<Time> {
        self.least().map(|(time, ..)| Time::from_ps(time))
    }

    pub fn events(&self) -> u64 {
        self.events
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

/// a copy goes on as the run would
impl<N: Node + Clone> Clone for Sequential<N>
where
    N::Message: Clone,
    N::Timer: Clone,
    N::Input: Clone,
{
    fn clone(&self) -> Sequential<N> {
        Sequential {
            nodes: self.nodes.clone(),
            out: self.out.copy(),
            inputs: self.inputs.clone(),
            checksums: self.checksums.clone(),
            now: self.now,
            events: self.events,
            stopped: self.stopped,
        }
    }
}
