//! delivers the events of a set of nodes in order. alone it is the whole of a
//! sequential run; several, each on a thread, are a parallel one

use super::checksum::Checksums;
use super::error::{Rule, Violation};
use super::inputs::Sealed;
use super::node::{Node, NodeId, Outbox, Outgoing, Source};
use super::queue::{Key, Queue};
use super::time::{Duration, Time};

/// the nodes of one partition of a run. places in its keys are places in `nodes`
pub(super) struct Engine<N: Node> {
    /// in order of their ids, so the order of places is the order of ids
    pub(super) nodes: Vec<N>,
    pub(super) ids: Vec<u32>,
    wires: Wires,
    queue: Queue<N::Message>,
    /// events of the time being delivered
    batch: Vec<(Key, N::Message)>,
    outbox: Outbox<N::Message, N::Record>,
    pub(super) checksums: Option<Checksums>,
    /// sent to nodes of other partitions and not yet handed over: partition, key, message
    pub(super) away: Vec<(u32, Key, N::Message)>,
    pub(super) now: u64,
    pub(super) delivered: u64,
}

struct Wires {
    partition: u32,
    /// edges of node `n`: `edges[first[n]..first[n + 1]]`
    first: Vec<u32>,
    edges: Vec<Edge>,
    /// per node: timers set so far
    timers: Vec<u64>,
}

struct Edge {
    /// partition of the node at the far end, and its place there
    partition: u32,
    to: u32,
    rank: u32,
    minimum: u64,
    /// arrival of the last send
    last: u64,
    sent: u64,
}

impl<N: Node> Engine<N> {
    /// one engine per partition. `partition_of[n]`: the partition of node `n`
    pub(super) fn split(
        sealed: Sealed<N>,
        partition_of: &[u32],
        partitions: usize,
        checksum: bool,
    ) -> Vec<Engine<N>> {
        let mut engines: Vec<Engine<N>> = (0..partitions as u32)
            .map(|partition| Engine {
                nodes: Vec::new(),
                ids: Vec::new(),
                wires: Wires {
                    partition,
                    first: vec![0],
                    edges: Vec::new(),
                    timers: Vec::new(),
                },
                queue: Queue::new(),
                batch: Vec::new(),
                outbox: Outbox::new(),
                checksums: None,
                away: Vec::new(),
                now: 0,
                delivered: 0,
            })
            .collect();
        let mut counts = vec![0u32; partitions];
        let place: Vec<u32> = (partition_of.iter())
            .map(|partition| {
                let count = &mut counts[*partition as usize];
                *count += 1;
                *count - 1
            })
            .collect();
        let mut edges = sealed.edges.into_iter();
        for (id, node) in (0..).zip(sealed.nodes) {
            let engine = &mut engines[partition_of[id as usize] as usize];
            engine.nodes.push(node);
            engine.ids.push(id);
            engine.wires.timers.push(0);
            let count = sealed.first[id as usize + 1] - sealed.first[id as usize];
            engine
                .wires
                .edges
                .extend(edges.by_ref().take(count as usize).map(|edge| Edge {
                    partition: partition_of[edge.to as usize],
                    to: place[edge.to as usize],
                    rank: edge.rank,
                    minimum: edge.minimum,
                    last: 0,
                    sent: 0,
                }));
            engine.wires.first.push(engine.wires.edges.len() as u32);
        }
        for ((time, node, message), seq) in sealed.events.into_iter().zip(0..) {
            let key = Key {
                time,
                place: spot(place[node as usize], Source::INPUT),
                seq,
            };
            engines[partition_of[node as usize] as usize]
                .queue
                .push(key, message);
        }
        for engine in &mut engines {
            engine.checksums = checksum.then(|| Checksums::new(engine.nodes.len()));
        }
        engines
    }

    /// delivers every event up to and including `limit`. `record`: key of the event, node, record
    pub(super) fn advance(
        &mut self,
        limit: u64,
        recording: bool,
        mut record: impl FnMut(Key, NodeId, N::Record),
    ) -> Result<(), Violation> {
        self.outbox.recording = recording;
        loop {
            self.queue.take(limit, &mut self.batch);
            if self.batch.is_empty() {
                return Ok(());
            }
            for (key, message) in self.batch.drain(..) {
                let (node, rank) = ((key.place >> 32) as u32, key.place as u32);
                self.now = key.time;
                self.delivered += 1;
                if let Some(checksums) = &mut self.checksums {
                    checksums.event(node as usize, key.time, rank, &message);
                }
                let now = Time::from_ps(key.time);
                self.nodes[node as usize].handle(now, Source::of(rank), message, &mut self.outbox);
                for (edge, delay, message) in self.outbox.sent.drain(..) {
                    match self.wires.key(node, key.time, edge, delay) {
                        Ok((partition, key)) if partition == self.wires.partition => {
                            self.queue.push(key, message)
                        }
                        Ok((partition, key)) => self.away.push((partition, key, message)),
                        Err(rule) => {
                            let node = NodeId(self.ids[node as usize]);
                            return Err(Violation {
                                time: now,
                                node,
                                rule,
                            });
                        }
                    }
                }
                for entry in self.outbox.records.drain(..) {
                    record(key, NodeId(self.ids[node as usize]), entry);
                }
            }
        }
    }

    /// takes an event sent from another partition
    pub(super) fn accept(&mut self, key: Key, message: N::Message) {
        self.queue.push(key, message);
    }

    pub(super) fn next(&self) -> Option<u64> {
        self.queue.least()
    }
}

impl Wires {
    /// checks one send or timer of `node`, and gives its place in the order and the partition it goes to
    fn key(
        &mut self,
        node: u32,
        now: u64,
        edge: Option<Outgoing>,
        delay: Duration,
    ) -> Result<(u32, Key), Rule> {
        let arrival = now.checked_add(delay.as_ps()).ok_or(Rule::TimeOverflow)?;
        let Some(number) = edge else {
            if delay == Duration::ZERO {
                return Err(Rule::ZeroTimer);
            }
            let seq = &mut self.timers[node as usize];
            *seq += 1;
            let key = Key {
                time: arrival,
                place: spot(node, Source::TIMER),
                seq: *seq,
            };
            return Ok((self.partition, key));
        };
        let (first, end) = (self.first[node as usize], self.first[node as usize + 1]);
        if number.0 >= end - first {
            return Err(Rule::NoSuchEdge(number));
        }
        let edge = &mut self.edges[(first + number.0) as usize];
        if delay.as_ps() < edge.minimum {
            let minimum = Duration::from_ps(edge.minimum);
            return Err(Rule::ShortDelay {
                edge: number,
                delay,
                minimum,
            });
        }
        if arrival < edge.last {
            let (arrival, last) = (Time::from_ps(arrival), Time::from_ps(edge.last));
            return Err(Rule::OutOfOrder {
                edge: number,
                arrival,
                last,
            });
        }
        edge.last = arrival;
        edge.sent += 1;
        Ok((
            edge.partition,
            Key {
                time: arrival,
                place: spot(edge.to, edge.rank),
                seq: edge.sent,
            },
        ))
    }
}

fn spot(node: u32, rank: u32) -> u64 {
    (node as u64) << 32 | rank as u64
}
