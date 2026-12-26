//! an open-loop sender: each flow goes out as full packets at link speed, one flow after
//! another. no ACK, no retransmission, no congestion control. for tests of ports and
//! switches, and as the least example of a `Transport`.
//! on a host with several ports, the entropy value of a packet picks its port

use super::directory::HostId;
use super::host::{Flow, Nic, Transport};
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
    waiting: VecDeque<Waiting>,
    sent: u32,
    /// bit `p`: the packet given to port `p` has not left yet
    busy: u64,
    /// by sender and `Flow::id`
    arrived: BTreeMap<(HostId, u32), Arrived>,
}

/// a flow not yet sent in full
#[derive(Clone, Copy)]
struct Waiting {
    flow: Flow,
    /// payload bytes not yet sent
    left: u64,
    began: Time,
    /// where port 0 of its receiver attaches: read once, since most hosts have one port
    first: Address,
}

/// header of a packet. `flow` is `Flow::id`
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct Segment {
    src: HostId,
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
    pub src: HostId,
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
            busy: 0,
            arrived: BTreeMap::new(),
        }
    }

    pub fn arrived(&self, src: HostId, flow: u32) -> Arrived {
        self.arrived.get(&(src, flow)).copied().unwrap_or_default()
    }

    /// entropy value of the next packet of `flow`, and the port it picks
    fn pick(&self, flow: &Flow, ports: u32) -> (u32, u32) {
        let entropy = if self.spray { self.sent } else { flow.id };
        match ports {
            // spares two divisions a packet
            1 => (entropy, 0),
            ports => (entropy / ports, entropy % ports),
        }
    }

    /// gives each port that is free its next packet
    fn fill<N: Nic<OpenLoop>>(&mut self, nic: &mut N) {
        while let Some(Waiting {
            flow, began, first, ..
        }) = self.waiting.front().copied()
        {
            let (entropy, port) = self.pick(&flow, nic.ports());
            if self.busy & (1 << port) != 0 {
                return;
            }
            let dst = match port {
                0 => first,
                port => resolve(flow.dst, port, nic),
            };
            let left = &mut self.waiting[0].left;
            let payload = (*left).min(u64::from(self.packet - self.header)) as u32;
            *left -= u64::from(payload);
            let last = *left == 0;
            let packet = Packet {
                dst,
                src: nic.address(port),
                bytes: self.header + payload,
                entropy,
                class: self.class,
                ecn: Ecn::Ect,
                trimmable: true,
                trimmed: false,
                header: Segment {
                    src: nic.host(),
                    flow: flow.id,
                    payload,
                    last,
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
            self.busy |= 1 << port;
            nic.notify_idle(port);
        }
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
        self.waiting.push_back(Waiting {
            flow,
            left: flow.size,
            began: nic.now(),
            first: resolve(flow.dst, 0, nic),
        });
        let (_, port) = self.pick(&flow, nic.ports());
        let free = self.busy & (1 << port) == 0 && nic.queue_length(port) == 0;
        if self.waiting.len() == 1 && free {
            self.fill(nic);
        }
    }

    fn receive<N: Nic<OpenLoop>>(&mut self, _: u32, packet: Packet<Segment>, nic: &mut N) {
        let Segment {
            src,
            flow,
            payload,
            last,
            began,
        } = packet.header;
        let arrived = self.arrived.entry((src, flow)).or_default();
        match packet.trimmed {
            true => arrived.trimmed += 1,
            false => {
                arrived.bytes += u64::from(payload);
                arrived.packets += 1;
            }
        }
        if last {
            let (arrived, fct) = (*arrived, nic.now() - began);
            nic.record(|| Done {
                src,
                flow,
                arrived,
                fct,
            });
            nic.received(src, flow);
        }
    }

    fn timer<N: Nic<OpenLoop>>(&mut self, _: (), _: &mut N) {}

    fn port_idle<N: Nic<OpenLoop>>(&mut self, port: u32, nic: &mut N) {
        self.busy &= !(1 << port);
        self.fill(nic);
    }
}
