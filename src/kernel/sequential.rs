//! the definition of a run: what is due first happens first, one node and one time after the
//! other. what `Parallel` is tested against, and slower

use super::cells::{Cells, NEVER, Queue};
use super::checksum::{Checksum, Checksums};
use super::edges::Edges;
use super::error::{InputError, Violation};
use super::inbox::{Delivery, Inbox, Order};
use super::inputs::{Inputs, instant, own_parts};
use super::node::{At, Away, Node, NodeId, Outbox, OutboxOf, Part};
use super::time::Time;
use super::trace::Sink;
use std::collections::VecDeque;

/// visits a node for each time at which something is due there, in order of time and node, and
/// each of its parts by itself
pub struct Sequential<N: Node> {
    nodes: Vec<N>,
    out: OutboxOf<N>,
    /// all parts, those of a node next to each other. and by node, its first
    parts: Vec<At>,
    first: Vec<u32>,
    /// by part, those not yet given
    inputs: Vec<VecDeque<(u64, N::Input)>>,
    /// by part: when it has something to do though no message comes
    next: Vec<u64>,
    checksums: Option<Checksums>,
    /// of a visit, for their memory
    items: Vec<Delivery<N::Message>>,
    order: Order,
    stopped: Option<Violation>,
}

impl<N: Node> Sequential<N> {
    pub fn new(inputs: Inputs<N>) -> Sequential<N> {
        Sequential::start(inputs, false)
    }

    /// the same run, hashing all that the nodes are given
    pub fn with_checksum(inputs: Inputs<N>) -> Sequential<N> {
        Sequential::start(inputs, true)
    }

    fn start(inputs: Inputs<N>, checksum: bool) -> Sequential<N> {
        let sealed = inputs.seal();
        let count = sealed.parts.len();
        let home: Vec<(u32, u32)> = (0..count as u32).map(|part| (0, part)).collect();
        let (mut edges, mut first, mut parts) = (Edges::default(), Vec::new(), Vec::new());
        for (place, part) in (0..).zip(&sealed.parts) {
            if part.number == 0 {
                let own = edges.node(sealed.edges(part.node), &home);
                first.push((place, own));
            }
            parts.push(At {
                part: *part,
                place,
                next: sealed.next(place),
                edges: first.last().map_or(0, |(_, own)| *own),
            });
        }
        let mut run = Sequential {
            checksums: checksum.then(|| Checksums::new(count)),
            nodes: sealed.nodes,
            out: Outbox::new(edges, Cells::none(), Away::Queue(Queue::new())),
            parts,
            first: first.into_iter().map(|(place, _)| place).collect(),
            inputs: (0..count).map(|_| VecDeque::new()).collect(),
            next: vec![NEVER; count],
            items: Vec::new(),
            order: Order::default(),
            stopped: None,
        };
        for (time, part, input) in sealed.events {
            run.inputs[part as usize].push_back((time, input));
            run.wake(part, time.min(run.next[part as usize]));
        }
        run
    }

    fn queue(&mut self) -> &mut Queue<N::Message> {
        match &mut self.out.away {
            Away::Queue(queue) => queue,
            Away::Threads(_) => unreachable!("made with a queue"),
        }
    }

    /// the part has something to do at `time`, and at no other time that was said before
    fn wake(&mut self, part: u32, time: u64) {
        let next = std::mem::replace(&mut self.next[part as usize], time);
        if time != next && time < NEVER {
            self.queue().wake(part, time);
        }
        let Sequential { next, out, .. } = self;
        if let Away::Queue(queue) = &mut out.away {
            queue.forget(next);
        }
    }

    fn least(&self) -> Option<(u64, u32)> {
        match &self.out.away {
            Away::Queue(queue) => queue.peek(),
            Away::Threads(_) => None,
        }
    }

    /// does all that is due up to and including `until`
    pub fn run(&mut self, until: Time, sink: &mut impl Sink<N::Record>) -> Result<(), Violation> {
        self.out.recording = sink.keeps();
        while self.stopped.is_none() {
            let Some((time, part)) = self.least().filter(|least| least.0 <= until.as_ps()) else {
                break;
            };
            self.visit(time, part);
            self.out.records.sort_by_key(|(.., lane, _)| *lane);
            for (time, part, _, record) in self.out.records.drain(..) {
                sink.record(Time::from_ps(time), part.node, record);
            }
        }
        self.stopped.map_or(Ok(()), Err)
    }

    fn visit(&mut self, time: u64, part: u32) {
        let at = part as usize;
        if self.next[at] <= time {
            self.next[at] = NEVER;
        }
        let Sequential {
            nodes,
            out,
            parts,
            inputs,
            checksums,
            items,
            order,
            ..
        } = self;
        if let Away::Queue(queue) = &mut out.away {
            queue.take(time, part, items);
        }
        let given = (&mut items[..], u32::MAX);
        let input = inputs[at].front().map_or(NEVER, |(time, _)| *time);
        let inputs = &mut inputs[at];
        let (this, times) = (parts[at], (time, time));
        let node = this.part.node;
        let mut inbox = Inbox::new(this.part.number, times, (inputs, input), given, order);
        let (came, last) = inbox.note((checksums, at), &out.bodies);
        out.came(last, came);
        out.begin(time, this);
        let next = nodes[node.0 as usize].visit(&mut inbox, out).as_ps();
        if let Some((now, rule)) = out.broken {
            out.records.clear();
            self.stopped = Some(Violation {
                time: Time::from_ps(now),
                node,
                rule,
            });
            return;
        }
        assert!(
            inbox.is_empty() && next > time,
            "a node does all that is due"
        );
        let input = inputs.front().map_or(NEVER, |(time, _)| *time);
        self.wake(part, next.min(input));
    }

    /// one more input, later than all that has happened. the same as if it had been given at
    /// the start, after the others of its node at that time
    pub fn event(&mut self, time: Time, node: NodeId, input: N::Input) -> Result<(), InputError> {
        let mut parts = own_parts(&self.first, self.parts.len(), node)?;
        let number = self.nodes[node.0 as usize].part(&input);
        let part = parts.nth(number as usize);
        let part = part.ok_or(InputError::NoSuchPart(Part { node, number }))?;
        if self.events() > 0 && time <= self.now() {
            return Err(InputError::Past(time));
        }
        let time = instant(time)?;
        let inputs = &mut self.inputs[part];
        let at = inputs.partition_point(|(other, _)| *other <= time);
        inputs.insert(at, (time, input));
        self.wake(part as u32, time.min(self.next[part]));
        Ok(())
    }

    /// time of the last event
    pub fn now(&self) -> Time {
        Time::from_ps(self.out.last)
    }

    /// time of the next
    pub fn next_event(&self) -> Option<Time> {
        self.least().map(|(time, _)| Time::from_ps(time))
    }

    /// inputs and messages that nodes were given, and what they did beside that
    pub fn events(&self) -> u64 {
        self.out.events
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
    N::Body: Clone,
    N::Input: Clone,
{
    fn clone(&self) -> Sequential<N> {
        Sequential {
            nodes: self.nodes.clone(),
            out: self.out.copy(),
            parts: self.parts.clone(),
            first: self.first.clone(),
            inputs: self.inputs.clone(),
            next: self.next.clone(),
            checksums: self.checksums.clone(),
            items: Vec::new(),
            order: Order::default(),
            stopped: self.stopped,
        }
    }
}
