//! BFC, backpressure flow control (Goyal et al., NSDI 2022). a switch gives each flow a queue
//! of its own while there are enough of them. a packet that finds its queue longer than what
//! drains in the RTT of a hop pauses the queue it came from, at the switch or host before this
//! one, until it has left and all others that did so too.
//! a queue is a traffic class, so the class of a packet that arrives is the queue it came from.
//! a flow is what has the same addresses and entropy value.
//! simplified: pause frames are not lost, so none is repeated

use super::{Asic, PacketOf, Program};
use crate::kernel::{Duration, Time};
use crate::model::packet::{Address, Packet};
use crate::model::port::{Admission, CLASSES, Port};
use crate::rapid;
use std::collections::VecDeque;
use std::convert::Infallible;

#[derive(Clone, Copy, Debug)]
pub struct Config {
    /// flows go in this class and those after it. packets of the classes before it, such as
    /// ACKs, are forwarded and no more
    pub first: u8,
    /// Th as time: what a queue takes to drain at its share of the link
    pub threshold: Duration,
    /// a packet can cause a pause though it is the only one of its flow queued here. without
    /// it short flows do not use up the queues before a port that is congested
    pub pause_single: bool,
    /// a flow with nothing queued here keeps its queue for this long
    pub sticky: Duration,
    /// of the flow table, for each port. flows with the same place in it share a queue
    pub entries: usize,
}

#[derive(Clone, Debug)]
pub struct Bfc {
    config: Config,
    /// empty until the first packet
    table: Vec<Entry>,
    /// by `slot`: the packets queued, in order
    queued: Vec<VecDeque<Queued>>,
    /// pauseCounter, by `slot` of the queue before: it is paused while this is not 0
    pauses: Vec<u32>,
}

/// place of the flow table
#[derive(Clone, Copy, Default, Debug)]
struct Entry {
    /// qAssignment. none before the first packet
    class: Option<u8>,
    /// how many are queued, and when one last left
    packets: u32,
    left: Time,
}

#[derive(Clone, Copy, Debug)]
struct Queued {
    entry: usize,
    /// `slot` of the queue it came from, if it pauses that
    pauses: Option<usize>,
}

fn slot(port: u32, class: u8) -> usize {
    port as usize * CLASSES + usize::from(class)
}

impl Bfc {
    pub fn new(config: Config) -> Bfc {
        Bfc {
            config,
            table: Vec::new(),
            queued: Vec::new(),
            pauses: Vec::new(),
        }
    }

    /// place of the flow of `packet`, which leaves by `port`
    fn entry<P>(&self, port: u32, packet: &Packet<P>) -> usize {
        let address = |host: Address| u64::from(host.switch()) << 32 | u64::from(host.port());
        let (src, dst) = (address(packet.src), address(packet.dst));
        let hash = rapid::hash(&[src, dst, packet.entropy.into()], 0);
        let entries = self.config.entries;
        port as usize * entries + ((u128::from(hash) * entries as u128) >> 64) as usize
    }

    /// a queue of `port` that is empty and not paused, or any if there is none
    fn assign<H, X: Asic<H, Bfc>>(&self, port: u32, asic: &mut X) -> u8 {
        let first = self.config.first;
        let count = asic.ports()[port as usize].classes() as u8 - first;
        let empty = |asic: &X, class: &u8| {
            let port = &asic.ports()[port as usize];
            port.packets(*class) == 0 && !port.is_paused(*class)
        };
        let classes = first..first + count;
        let spare = classes.clone().filter(|class| empty(asic, class)).count();
        if spare == 0 {
            return first + asic.random().below(count.into()) as u8;
        }
        let pick = asic.random().below(spare as u64) as usize;
        let mut classes = classes.filter(|class| empty(asic, class));
        classes.nth(pick).expect("counted")
    }

    /// queues that have packets and are not paused share the link
    fn is_long(&self, port: &Port, class: u8) -> bool {
        let queued = port.class_queue_length(class);
        let drains = |queues| port.speed().time(queued * queues) <= self.config.threshold;
        let classes = self.config.first..port.classes() as u8;
        if drains(classes.len() as u64) {
            return false;
        }
        let active = |class: &u8| port.packets(*class) > 0 && !port.is_paused(*class);
        !drains(classes.filter(active).count().max(1) as u64)
    }
}

impl<H> Program<H> for Bfc {
    type Shim = ();
    type Message = Infallible;
    type Timer = Infallible;
    type Input = Infallible;
    type Record = Infallible;
    type PortState = ();

    const DEQUEUED: bool = true;
    const FLOWS_BY_ENTROPY: bool = true;

    fn ingress<X: Asic<H, Self>>(
        &mut self,
        from: u32,
        mut packet: PacketOf<H, Self>,
        asic: &mut X,
    ) {
        let Some(port) = asic.route(&mut packet) else {
            return asic.unroutable(packet);
        };
        if packet.class < self.config.first {
            asic.send(port, packet);
            return;
        }
        if self.table.is_empty() {
            let flows = u32::MAX << self.config.first;
            assert!(
                asic.ports().iter().all(|port| port.is_fifo(flows)),
                "a queue of a flow is first in, first out, and does not trim"
            );
            let ports = asic.ports().len();
            self.table = vec![Entry::default(); ports * self.config.entries];
            let slots = ports * CLASSES;
            self.queued = vec![VecDeque::new(); slots];
            self.pauses = vec![0; slots];
        }
        let entry = self.entry(port, &packet);
        let Entry {
            class,
            packets,
            left,
        } = self.table[entry];
        let keeps = packets > 0 || asic.now() - left < self.config.sticky;
        let class = class.filter(|_| keeps);
        let class = class.unwrap_or_else(|| self.assign(port, asic));
        let before = std::mem::replace(&mut packet.class, class);
        match asic.send(port, packet) {
            Admission::Accepted => {}
            Admission::Dropped => return,
            Admission::Trimmed => panic!("a queue of a flow does not trim"),
        }
        let may_pause = self.config.pause_single || self.table[entry].packets > 0;
        let pauses = may_pause && self.is_long(&asic.ports()[port as usize], class);
        let pauses = pauses.then_some(slot(from, before));
        self.table[entry].class = Some(class);
        self.table[entry].packets += 1;
        self.queued[slot(port, class)].push_back(Queued { entry, pauses });
        if let Some(slot) = pauses {
            self.pauses[slot] += 1;
            if self.pauses[slot] == 1 {
                asic.pause(from, before, true);
            }
        }
    }

    fn dequeued<X: Asic<H, Self>>(&mut self, port: u32, class: u8, asic: &mut X) {
        if class < self.config.first {
            return;
        }
        let queue = &mut self.queued[slot(port, class)];
        let Queued { entry, pauses } = queue.pop_front().expect("sent before it left");
        self.table[entry].packets -= 1;
        self.table[entry].left = asic.now();
        if let Some(slot) = pauses {
            self.pauses[slot] -= 1;
            if self.pauses[slot] == 0 {
                let (from, class) = (slot / CLASSES, slot % CLASSES);
                asic.pause(from as u32, class as u8, false);
            }
        }
    }
}
