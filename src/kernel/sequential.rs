//! the definition of a run: what is due first happens first, one node and one time after the
//! other. what `Parallel` is tested against, and slower

use super::cells::{Cells, NEVER, Queue};
use super::checksum::{Checksum, Checksums};
use super::edges::Edges;
use super::error::{InputError, Violation};
use super::inbox::{Delivery, Inbox, Order};
use super::inputs::{Inputs, instant};
use super::node::{Away, Node, NodeId, Outbox, OutboxOf};
use super::time::Time;
use super::trace::Sink;
use std::collections::VecDeque;

/// visits a node for each time at which something is due there, in order of time and node
pub struct Sequential<N: Node> {
    nodes: Vec<N>,
    out: OutboxOf<N>,
    /// by node, for `Outbox::begin`
    edges: Vec<(u32, u32)>,
    /// by node, those not yet given
    inputs: Vec<VecDeque<(u64, N::Input)>>,
    /// by node: when it has something to do though no message comes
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
        let count = sealed.nodes.len();
        let home: Vec<(u32, u32)> = (0..count as u32).map(|node| (0, node)).collect();
        let mut all = Edges::default();
        let edges = (0..count as u32).map(|node| all.node(sealed.from(node), &home));
        let edges = edges.collect();
        let mut run = Sequential {
            checksums: checksum.then(|| Checksums::new(count)),
            nodes: sealed.nodes,
            out: Outbox::new(all, Cells::none(), Away::Queue(Queue::new())),
            edges,
            inputs: (0..count).map(|_| VecDeque::new()).collect(),
            next: vec![NEVER; count],
            items: Vec::new(),
            order: Order::default(),
            stopped: None,
        };
        for (time, node, input) in sealed.events {
            run.inputs[node as usize].push_back((time, input));
            run.wake(node, time.min(run.next[node as usize]));
        }
        run
    }

    fn queue(&mut self) -> &mut Queue<N::Message> {
        match &mut self.out.away {
            Away::Queue(queue) => queue,
            Away::Threads(_) => unreachable!("made with a queue"),
        }
    }

    /// the node has something to do at `time`, and at no other time that was said before
    fn wake(&mut self, node: u32, time: u64) {
        let next = std::mem::replace(&mut self.next[node as usize], time);
        if time != next && time < NEVER {
            self.queue().wake(node, time);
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
            let Some((time, node)) = self.least().filter(|least| least.0 <= until.as_ps()) else {
                break;
            };
            self.visit(time, node);
            self.out.records.sort_by_key(|(.., lane, _)| *lane);
            for (time, node, _, record) in self.out.records.drain(..) {
                sink.record(Time::from_ps(time), node, record);
            }
        }
        self.stopped.map_or(Ok(()), Err)
    }

    fn visit(&mut self, time: u64, node: u32) {
        let at = node as usize;
        if self.next[at] <= time {
            self.next[at] = NEVER;
        }
        let Sequential {
            nodes,
            out,
            edges,
            inputs,
            checksums,
            items,
            order,
            ..
        } = self;
        if let Away::Queue(queue) = &mut out.away {
            queue.take(time, node, items);
        }
        let given = (&mut items[..], u32::MAX);
        let input = inputs[at].front().map_or(NEVER, |(time, _)| *time);
        let inputs = &mut inputs[at];
        let mut inbox = Inbox::new((time, time), (inputs, input), given, order);
        let (came, last) = inbox.note((checksums, at), &out.bodies);
        out.came(last, came);
        out.begin(time, NodeId(node), edges[at]);
        let next = nodes[at].visit(&mut inbox, out).as_ps();
        if let Some((now, rule)) = out.broken {
            out.records.clear();
            self.stopped = Some(Violation {
                time: Time::from_ps(now),
                node: NodeId(node),
                rule,
            });
            return;
        }
        assert!(
            inbox.is_empty() && next > time,
            "a node does all that is due"
        );
        let input = inputs.front().map_or(NEVER, |(time, _)| *time);
        self.wake(node, next.min(input));
    }

    /// one more input, later than all that has happened. the same as if it had been given at
    /// the start, after the others of its node at that time
    pub fn event(&mut self, time: Time, node: NodeId, input: N::Input) -> Result<(), InputError> {
        if node.0 as usize >= self.nodes.len() {
            return Err(InputError::NoSuchNode(node));
        }
        if self.events() > 0 && time <= self.now() {
            return Err(InputError::Past(time));
        }
        let time = instant(time)?;
        let inputs = &mut self.inputs[node.0 as usize];
        let at = inputs.partition_point(|(other, _)| *other <= time);
        inputs.insert(at, (time, input));
        self.wake(node.0, time.min(self.next[node.0 as usize]));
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
            edges: self.edges.clone(),
            inputs: self.inputs.clone(),
            next: self.next.clone(),
            checksums: self.checksums.clone(),
            items: Vec::new(),
            order: Order::default(),
            stopped: self.stopped,
        }
    }
}
