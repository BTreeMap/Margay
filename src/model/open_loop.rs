//! an open-loop sender: each flow goes out as full packets at link speed, one flow after
//! another. no ACK, no retransmission, no congestion control. for tests of ports and
//! switches, and as the least example of a `Transport`. a flow that loses a packet never
//! completes: `OpenLoop::received` has what came of it.
//! on a host with several ports, the entropy value of a packet picks one that leads to the
//! receiver

use super::directory::HostId;
use super::host::{Flow, Nic, Transport};
use super::packet::{Address, Ecn, Packet, Trim};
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
    waiting: VecDeque<Waiting>,
    sent: u32,
    /// bit `p`: port `p` has packets of ours and calls `port_idle` once they have left.
    /// while a flow waits, the port of its next packet is one of these
    busy: u64,
    /// by sender and `Flow::id`: what has arrived, and how many packets the flow has once
    /// its last one says so
    received: BTreeMap<(HostId, u32), (Received, Option<u32>)>,
}

/// a flow not yet sent in full
#[derive(Clone, Copy)]
struct Waiting {
    flow: Flow,
    packets: u32,
    /// payload bytes not yet sent
    left: u64,
    began: Time,
    /// that lead to its receiver, by bit
    ports: u64,
    /// where port 0 of its receiver attaches: read once, since most hosts have one port
    first: Address,
}

/// header of a packet. `flow` is `Flow::id`
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct Segment {
    src: HostId,
    flow: u32,
    payload: u32,
    /// on the last packet of a flow, how many it has. 0 on the others
    packets: u32,
    /// `Transport::start` of its flow
    began: Time,
}

/// what has arrived of one flow
#[derive(Clone, Copy, PartialEq, Eq, Default, Debug)]
pub struct Received {
    /// payload bytes
    pub bytes: u64,
    /// packets that came whole, and trimmed
    pub packets: u64,
    pub trimmed: u64,
    /// when the latest of them came
    pub latest: Time,
}

/// written by a receiver when every packet of a flow has arrived whole
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Done {
    pub src: HostId,
    pub flow: u32,
    /// flow completion time: from `Transport::start` at the sender to the last arrival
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
            busy: 0,
            received: BTreeMap::new(),
        }
    }

    /// of flow `flow` from `src`, complete or not
    pub fn received(&self, src: HostId, flow: u32) -> Received {
        (self.received.get(&(src, flow))).map_or_else(Received::default, |(arrived, _)| *arrived)
    }

    /// entropy value of the next packet of `flow`, and the port it picks
    fn pick(&self, flow: &Flow, mut ports: u64) -> (u32, u32) {
        let entropy = if self.spray { self.sent } else { flow.id };
        // spares two divisions a packet
        if ports == 1 {
            return (entropy, 0);
        }
        let count = ports.count_ones();
        for _ in 0..entropy % count {
            ports &= ports - 1;
        }
        (entropy / count, ports.trailing_zeros())
    }

    /// gives each port that is free its next packet
    fn fill<N: Nic<OpenLoop>>(&mut self, nic: &mut N) {
        while let Some(Waiting {
            flow,
            packets,
            began,
            ports,
            first,
            ..
        }) = self.waiting.front().copied()
        {
            let (entropy, port) = self.pick(&flow, ports);
            if self.busy & (1 << port) != 0 {
                return;
            }
            let dst = match port {
                0 => first,
                port => resolve(flow.dst, port, nic),
            };
            let mss = self.packet - self.header;
            let left = &mut self.waiting[0].left;
            let payload = (*left).min(u64::from(mss)) as u32;
            *left -= u64::from(payload);
            let last = *left == 0;
            let packet = Packet {
                dst,
                src: nic.address(port),
                bytes: self.header + payload,
                entropy,
                rank: 0,
                class: self.class,
                ecn: Ecn::Ect,
                trim: Trim::Trimmable,
                header: Segment {
                    src: nic.host(),
                    flow: flow.id,
                    payload,
                    packets: if last { packets } else { 0 },
                    began,
                },
            };
            if last {
                self.waiting.pop_front();
            }
            self.sent = self.sent.wrapping_add(1);
            nic.send(port, packet);
            if last {
                nic.sent(flow);
            }
            if self.waiting.is_empty() {
                return;
            }
            self.wait_for(port, nic);
        }
    }

    fn wait_for<N: Nic<OpenLoop>>(&mut self, port: u32, nic: &mut N) {
        self.busy |= 1 << port;
        nic.notify_idle(port);
    }
}

fn resolve<N: Nic<OpenLoop>>(host: HostId, port: u32, nic: &N) -> Address {
    (nic.directory().address(host, port))
        .unwrap_or_else(|| panic!("a flow to host {}, which has no port {port}", host.0))
}

impl Transport for OpenLoop {
    type Header = Segment;
    type Timer = ();
    type Record = Done;

    fn start<N: Nic<OpenLoop>>(&mut self, flow: Flow, nic: &mut N) {
        assert!(nic.ports() <= 64, "at most 64 ports");
        let first = resolve(flow.dst, 0, nic);
        let ports = match nic.ports() {
            1 => 1,
            _ => {
                (nic.directory().ports(nic.host(), flow.dst)).fold(0, |bits, port| bits | 1 << port)
            }
        };
        self.waiting.push_back(Waiting {
            flow,
            packets: flow.packets(self.packet - self.header),
            left: flow.size,
            began: nic.now(),
            ports,
            first,
        });
        if self.waiting.len() > 1 {
            return;
        }
        // the last packet of an earlier flow may be queued there still, and `busy` unset
        let (_, port) = self.pick(&flow, ports);
        match nic.queue_length(port) {
            0 => self.fill(nic),
            _ => self.wait_for(port, nic),
        }
    }

    fn receive<N: Nic<OpenLoop>>(&mut self, _: u32, packet: Packet<Segment>, nic: &mut N) {
        let Segment {
            src,
            flow,
            payload,
            packets,
            began,
        } = packet.header;
        let (arrived, total) = self.received.entry((src, flow)).or_default();
        arrived.latest = nic.now();
        if packets > 0 {
            *total = Some(packets);
        }
        if packet.trim.trimmed() {
            arrived.trimmed += 1;
            return;
        }
        arrived.bytes += u64::from(payload);
        arrived.packets += 1;
        if total.is_some_and(|total| arrived.packets == u64::from(total)) {
            let fct = nic.now() - began;
            nic.record(|| Done { src, flow, fct });
            nic.received(src, flow);
        }
    }

    fn timer<N: Nic<OpenLoop>>(&mut self, _: (), _: &mut N) {}

    fn port_idle<N: Nic<OpenLoop>>(&mut self, port: u32, nic: &mut N) {
        self.busy &= !(1 << port);
        self.fill(nic);
    }
}
