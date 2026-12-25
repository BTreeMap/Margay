//! the definition of a run: one queue of pending events, least first

use super::digest::{Digest, Digests};
use super::error::{Rule, Violation};
use super::inputs::Inputs;
use super::node::{Node, NodeId, Outbox, Outgoing, Source};
use super::queue::{Key, Queue};
use super::time::{Duration, Time};
use super::trace::Sink;

/// delivers events one at a time, in order of time, node, source, sending
pub struct Sequential<N: Node> {
    nodes: Vec<N>,
    wires: Wires,
    queue: Queue<N::Message>,
    /// events of the time being delivered
    batch: Vec<(Key, N::Message)>,
    outbox: Outbox<N::Message, N::Record>,
    digests: Option<Digests>,
    now: u64,
    delivered: u64,
    stopped: Option<Violation>,
}

struct Wires {
    /// edges of node `n`: `edges[first[n]..first[n + 1]]`
    first: Vec<u32>,
    edges: Vec<Edge>,
    /// per node: timers set so far
    timers: Vec<u64>,
}

struct Edge {
    to: u32,
    rank: u32,
    minimum: u64,
    /// arrival of the last send
    last: u64,
    sent: u64,
}

impl<N: Node> Sequential<N> {
    /// a run at time zero
    pub fn new(inputs: Inputs<N>) -> Sequential<N> {
        let sealed = inputs.seal();
        let edges = sealed.edges.into_iter().map(|edge| Edge {
            to: edge.to,
            rank: edge.rank,
            minimum: edge.minimum,
            last: 0,
            sent: 0,
        });
        let mut queue = Queue::new();
        for ((time, node, message), seq) in sealed.events.into_iter().zip(0..) {
            let place = place(node, Source::INPUT);
            queue.push(Key { time, place, seq }, message);
        }
        queue.settle();
        Sequential {
            wires: Wires {
                first: sealed.first,
                edges: edges.collect(),
                timers: vec![0; sealed.nodes.len()],
            },
            nodes: sealed.nodes,
            queue,
            batch: Vec::new(),
            outbox: Outbox::new(),
            digests: None,
            now: 0,
            delivered: 0,
            stopped: None,
        }
    }

    /// the same run, hashing every event it delivers
    pub fn with_digest(inputs: Inputs<N>) -> Sequential<N> {
        let mut run = Sequential::new(inputs);
        run.digests = Some(Digests::new(run.nodes.len()));
        run
    }

    /// delivers every event up to and including `until`
    pub fn run(&mut self, until: Time, sink: &mut impl Sink<N::Record>) -> Result<(), Violation> {
        if let Some(violation) = self.stopped {
            return Err(violation);
        }
        self.outbox.recording = sink.keeps();
        while self.queue.next().is_some_and(|time| time <= until.as_ps()) {
            self.queue.take(&mut self.batch);
            for (key, message) in self.batch.drain(..) {
                let (node, rank) = ((key.place >> 32) as u32, key.place as u32);
                self.now = key.time;
                self.delivered += 1;
                if let Some(digests) = &mut self.digests {
                    digests.event(node as usize, key.time, rank, &message);
                }
                let now = Time::from_ps(key.time);
                self.nodes[node as usize].handle(now, Source::of(rank), message, &mut self.outbox);
                for (edge, delay, message) in self.outbox.sent.drain(..) {
                    match self.wires.key(node, key.time, edge, delay) {
                        Ok(key) => self.queue.push(key, message),
                        Err(rule) => {
                            let violation = Violation {
                                time: now,
                                node: NodeId(node),
                                rule,
                            };
                            self.stopped = Some(violation);
                            return Err(violation);
                        }
                    }
                }
                for record in self.outbox.records.drain(..) {
                    sink.record(now, NodeId(node), record);
                }
            }
            self.queue.settle();
        }
        Ok(())
    }

    /// time of the last event delivered
    pub fn now(&self) -> Time {
        Time::from_ps(self.now)
    }

    /// time of the next event, if one is pending
    pub fn next(&self) -> Option<Time> {
        self.queue.next().map(Time::from_ps)
    }

    /// events delivered so far
    pub fn delivered(&self) -> u64 {
        self.delivered
    }

    /// nodes, in the order they were added
    pub fn nodes(&self) -> &[N] {
        &self.nodes
    }

    /// digest of the events delivered so far, if the run hashes them
    pub fn digest(&self) -> Option<Digest> {
        self.digests.as_ref().map(Digests::total)
    }
}

impl Wires {
    /// checks one send or timer of `node` and gives its place in the order
    fn key(
        &mut self,
        node: u32,
        now: u64,
        edge: Option<Outgoing>,
        delay: Duration,
    ) -> Result<Key, Rule> {
        let arrival = now.checked_add(delay.as_ps()).ok_or(Rule::TimeOverflow)?;
        let Some(number) = edge else {
            if delay == Duration::ZERO {
                return Err(Rule::ZeroTimer);
            }
            let seq = &mut self.timers[node as usize];
            *seq += 1;
            return Ok(Key {
                time: arrival,
                place: place(node, Source::TIMER),
                seq: *seq,
            });
        };
        let (first, end) = (self.first[node as usize], self.first[node as usize + 1]);
        if number.0 >= end - first {
            return Err(Rule::NoSuchEdge(number));
        }
        let edge = &mut self.edges[(first + number.0) as usize];
        if delay.as_ps() < edge.minimum {
            return Err(Rule::ShortDelay {
                edge: number,
                delay,
                minimum: Duration::from_ps(edge.minimum),
            });
        }
        if arrival < edge.last {
            return Err(Rule::OutOfOrder {
                edge: number,
                arrival: Time::from_ps(arrival),
                last: Time::from_ps(edge.last),
            });
        }
        edge.last = arrival;
        edge.sent += 1;
        Ok(Key {
            time: arrival,
            place: place(edge.to, edge.rank),
            seq: edge.sent,
        })
    }
}

fn place(node: u32, rank: u32) -> u64 {
    (node as u64) << 32 | rank as u64
}
