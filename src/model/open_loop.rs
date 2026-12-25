//! an open-loop sender: each flow goes out as full packets at link speed, one flow after
//! another. no ACK, no retransmission, no congestion control. for tests of ports and
//! switches, and as the least example of a `Transport`

use super::host::{Nic, Transport};
use super::packet::{Address, Ecn, Packet};
use crate::kernel::{Duration, Time};
use std::collections::{BTreeMap, VecDeque};

#[derive(Clone)]
pub struct OpenLoop {
    /// bytes of a full packet, of which `header` are not payload
    packet: u32,
    header: u32,
    class: u8,
    /// a new entropy value for every packet, else the flow's id for all of them
    spray: bool,
    waiting: VecDeque<(Flow, Time)>,
    sent: u32,
    /// by sender and `Flow::id`
    arrived: BTreeMap<(Address, u32), Arrived>,
}

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct Flow {
    pub dst: Address,
    /// unique at its sender
    pub id: u32,
    /// payload bytes
    pub size: u64,
}

/// header of a packet. `flow` is `Flow::id`
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct Segment {
    flow: u32,
    payload: u32,
    last: bool,
    /// `Transport::start` of its flow
    began: Time,
}

/// what has arrived of one flow
#[derive(Clone, Copy, PartialEq, Eq, Default, Debug)]
pub struct Arrived {
    /// payload bytes
    pub bytes: u64,
    /// packets that came whole, and trimmed
    pub packets: u64,
    pub trimmed: u64,
}

/// written by a receiver when the last packet its sender made arrives, whatever arrived
/// before it
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Done {
    pub src: Address,
    pub flow: u32,
    pub arrived: Arrived,
    /// flow completion time: from `Transport::start` at the sender to this packet
    pub fct: Duration,
}

impl OpenLoop {
    /// `packet` bytes to a full packet, `header` of them not payload
    pub fn new(packet: u32, header: u32, class: u8, spray: bool) -> OpenLoop {
        assert!(header < packet, "a packet longer than its header");
        OpenLoop {
            packet,
            header,
            class,
            spray,
            waiting: VecDeque::new(),
            sent: 0,
            arrived: BTreeMap::new(),
        }
    }

    pub fn arrived(&self, src: Address, flow: u32) -> Arrived {
        self.arrived.get(&(src, flow)).copied().unwrap_or_default()
    }

    fn next(&mut self, nic: &mut Nic<OpenLoop>) {
        let Some((flow, began)) = self.waiting.front_mut() else {
            return;
        };
        let payload = flow.size.min(u64::from(self.packet - self.header)) as u32;
        flow.size -= u64::from(payload);
        let packet = Packet {
            dst: flow.dst,
            src: nic.address(0),
            bytes: self.header + payload,
            entropy: if self.spray { self.sent } else { flow.id },
            class: self.class,
            ecn: Ecn::Ect,
            trimmable: true,
            trimmed: false,
            header: Segment {
                flow: flow.id,
                payload,
                last: flow.size == 0,
                began: *began,
            },
        };
        if flow.size == 0 {
            self.waiting.pop_front();
        }
        self.sent = self.sent.wrapping_add(1);
        nic.send(0, packet);
        if !self.waiting.is_empty() {
            nic.notify_idle(0);
        }
    }
}

impl Transport for OpenLoop {
    type Header = Segment;
    type Timer = ();
    type Start = Flow;
    type Record = Done;

    fn start(&mut self, flow: Flow, nic: &mut Nic<OpenLoop>) {
        self.waiting.push_back((flow, nic.now()));
        if self.waiting.len() == 1 && nic.queue_length(0) == 0 {
            self.next(nic);
        }
    }

    fn receive(&mut self, _: u32, packet: Packet<Segment>, nic: &mut Nic<OpenLoop>) {
        let Segment {
            flow,
            payload,
            last,
            began,
        } = packet.header;
        let arrived = self.arrived.entry((packet.src, flow)).or_default();
        match packet.trimmed {
            true => arrived.trimmed += 1,
            false => {
                arrived.bytes += u64::from(payload);
                arrived.packets += 1;
            }
        }
        if last {
            let (src, arrived, fct) = (packet.src, *arrived, nic.now() - began);
            nic.record(|| Done {
                src,
                flow,
                arrived,
                fct,
            });
        }
    }

    fn timer(&mut self, _: (), _: &mut Nic<OpenLoop>) {}

    fn port_idle(&mut self, _: u32, nic: &mut Nic<OpenLoop>) {
        self.next(nic);
    }
}
