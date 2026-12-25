//! NDP (Handley et al., SIGCOMM 2017), as htsim models it under its strategy
//! `perm`. a sender puts a first window on the wire and then one packet for
//! each pull. a receiver acknowledges every packet, asks again for one that
//! arrives trimmed, and paces its pulls at the rate of its link, a flow at a
//! time in turn. each packet takes the next path of a shuffled list.
//! as there: no retransmission timer, so a packet whose header is lost too is
//! lost for good

use super::host::{Nic, Transport};
use super::packet::{Address, Ecn, Packet};
use super::random::Random;
use crate::kernel::{Duration, Time};
use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::ops::Bound;

/// `presets` has htsim's and the paper's
#[derive(Clone, Copy, Debug)]
pub struct Config {
    /// payload bytes of a full packet
    pub mss: u32,
    /// header bytes of a packet, and all of an ACK, a NACK or a PULL
    pub header: u32,
    /// in packets
    pub initial_window: u32,
    /// time between two PULLs of a receiver
    pub pull_interval: Duration,
    /// traffic class of data. control goes in class 0
    pub class: u8,
}

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct Flow {
    pub dst: Address,
    /// unique at its sender
    pub id: u32,
    /// payload bytes
    pub size: u64,
    /// paths to the receiver, named 0 to `paths - 1` by the entropy value of a packet
    pub paths: u32,
}

/// header of an NDP packet. `flow` is `Flow::id`, `seq` counts packets from 0
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Segment {
    Data {
        flow: u32,
        seq: u32,
        /// no packet follows it
        last: bool,
        /// paths back to the sender, for ACK, NACK and PULL
        paths: u32,
    },
    Ack {
        flow: u32,
        seq: u32,
        /// every packet before this one has arrived
        cum_ack: u32,
        /// pull counter: packets the receiver has asked for beyond the initial window
        pullno: u32,
        /// the sender may act on `pullno` now
        pull: bool,
    },
    /// the packet arrived trimmed
    Nack {
        flow: u32,
        seq: u32,
        pullno: u32,
        pull: bool,
    },
    Pull {
        flow: u32,
        pullno: u32,
    },
}

/// written by a sender when the last packet of its flow is acknowledged
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Done {
    pub dst: Address,
    pub flow: u32,
    /// packets sent again
    pub retransmits: u32,
    /// flow completion time: from `Transport::start` to the last ACK at the sender
    pub fct: Duration,
}

/// NDP at one host
#[derive(Clone)]
pub struct Ndp {
    config: Config,
    random: Random,
    /// by `Flow::id`
    senders: BTreeMap<u32, Sender>,
    /// by sender and `Flow::id`
    receivers: BTreeMap<(Address, u32), Receiver>,
    pacer: Pacer,
}

#[derive(Clone)]
struct Sender {
    dst: Address,
    packets: u32,
    sent: u32,
    /// NACKed, not yet sent again
    rtx: BTreeSet<u32>,
    retransmits: u32,
    /// highest pull counter heard, and how many of its pulls are used
    pullno: u32,
    pulled: u32,
    paths: Permutation,
    began: Time,
}

#[derive(Clone)]
struct Receiver {
    cum_ack: u32,
    /// out-of-order packets
    ooo: BTreeSet<u32>,
    pullno: u32,
    last: Option<u32>,
    paths: Permutation,
}

/// the paths to one host, each used once before any is used again
#[derive(Clone)]
struct Permutation {
    order: Vec<u32>,
    at: usize,
}

/// spaces the PULLs of all flows in, one flow at a time in turn
#[derive(Clone)]
struct Pacer {
    last: Time,
    armed: bool,
    /// per flow in: pull counters not yet sent
    waiting: BTreeMap<(Address, u32), VecDeque<u32>>,
    /// flow whose PULL went last
    turn: Option<(Address, u32)>,
}

impl Permutation {
    fn new(paths: u32, random: &mut Random) -> Permutation {
        let mut paths = Permutation {
            order: (0..paths.max(1)).collect(),
            at: 0,
        };
        paths.shuffle(random);
        paths
    }

    fn shuffle(&mut self, random: &mut Random) {
        for left in (1..self.order.len()).rev() {
            self.order
                .swap(left, random.below(left as u64 + 1) as usize);
        }
    }

    fn next(&mut self, random: &mut Random) -> u32 {
        self.at += 1;
        if self.at >= self.order.len() {
            self.shuffle(random);
            self.at = 0;
        }
        self.order[self.at]
    }
}

impl Ndp {
    /// `random`: the stream this host shuffles its paths with
    pub fn new(config: Config, random: Random) -> Ndp {
        let pacer = Pacer {
            last: Time::ZERO,
            armed: false,
            waiting: BTreeMap::new(),
            turn: None,
        };
        Ndp {
            config,
            random,
            senders: BTreeMap::new(),
            receivers: BTreeMap::new(),
            pacer,
        }
    }

    fn control(&mut self, to: Address, entropy: u32, header: Segment, nic: &mut Nic<Ndp>) {
        let packet = Packet {
            dst: to,
            src: nic.address(),
            bytes: self.config.header,
            entropy,
            class: 0,
            ecn: Ecn::NotEct,
            trimmable: false,
            trimmed: false,
            header,
        };
        nic.send(packet);
    }

    /// sends an acknowledgement, with the pull if the pacer lets one go now
    fn answer(
        &mut self,
        flow: (Address, u32),
        entropy: u32,
        mut header: Segment,
        nic: &mut Nic<Ndp>,
    ) {
        let (Segment::Ack { pullno, pull, .. } | Segment::Nack { pullno, pull, .. }) = &mut header
        else {
            return;
        };
        let since = nic.now() - self.pacer.last;
        let idle = self.pacer.waiting.values().all(VecDeque::is_empty);
        if idle && since >= self.config.pull_interval {
            self.pacer.last = nic.now();
        } else {
            if idle && !self.pacer.armed {
                self.pacer.armed = true;
                nic.timer(self.config.pull_interval - since, ());
            }
            self.pacer
                .waiting
                .entry(flow)
                .or_default()
                .push_back(*pullno);
            // the pull carries the count. this answer must not: its sender would run ahead
            (*pullno, *pull) = (0, false);
        }
        self.control(flow.0, entropy, header, nic);
    }

    /// uses the pulls a sender has heard of: a packet asked for again first, else a new one
    fn pull(&mut self, flow: u32, heard: u32, nic: &mut Nic<Ndp>) {
        let Ndp {
            config,
            random,
            senders,
            ..
        } = self;
        let Some(sender) = senders.get_mut(&flow) else {
            return;
        };
        sender.pullno = sender.pullno.max(heard);
        while sender.pulled < sender.pullno && sender.send(flow, config, random, nic) {
            sender.pulled += 1;
        }
    }
}

impl Sender {
    fn send(
        &mut self,
        flow: u32,
        config: &Config,
        random: &mut Random,
        nic: &mut Nic<Ndp>,
    ) -> bool {
        let seq = match self.rtx.pop_first() {
            Some(seq) => {
                self.retransmits += 1;
                seq
            }
            None if self.sent < self.packets => {
                self.sent += 1;
                self.sent - 1
            }
            None => return false,
        };
        let packet = Packet {
            dst: self.dst,
            src: nic.address(),
            bytes: config.mss + config.header,
            entropy: self.paths.next(random),
            class: config.class,
            ecn: Ecn::NotEct,
            trimmable: true,
            trimmed: false,
            header: Segment::Data {
                flow,
                seq,
                last: seq + 1 == self.packets,
                paths: self.paths.order.len() as u32,
            },
        };
        nic.send(packet);
        true
    }
}

impl Transport for Ndp {
    type Header = Segment;
    type Timer = ();
    type Start = Flow;
    type Record = Done;

    fn start(&mut self, flow: Flow, nic: &mut Nic<Ndp>) {
        let packets = flow.size.div_ceil(u64::from(self.config.mss)) as u32;
        let mut sender = Sender {
            dst: flow.dst,
            packets,
            sent: 0,
            rtx: BTreeSet::new(),
            retransmits: 0,
            pullno: 0,
            pulled: 0,
            paths: Permutation::new(flow.paths, &mut self.random),
            began: nic.now(),
        };
        for _ in 0..self.config.initial_window.min(packets) {
            sender.send(flow.id, &self.config, &mut self.random, nic);
        }
        self.senders.insert(flow.id, sender);
    }

    fn receive(&mut self, packet: Packet<Segment>, nic: &mut Nic<Ndp>) {
        match packet.header {
            Segment::Data {
                flow,
                seq,
                last,
                paths,
            } => {
                let key = (packet.src, flow);
                let random = &mut self.random;
                let receiver = self.receivers.entry(key).or_insert_with(|| Receiver {
                    cum_ack: 0,
                    ooo: BTreeSet::new(),
                    pullno: 0,
                    last: None,
                    paths: Permutation::new(paths, random),
                });
                receiver.pullno += 1;
                let (pullno, entropy) = (receiver.pullno, receiver.paths.next(&mut self.random));
                if packet.trimmed {
                    let nack = Segment::Nack {
                        flow,
                        seq,
                        pullno,
                        pull: true,
                    };
                    return self.answer(key, entropy, nack, nic);
                }
                if last {
                    receiver.last = Some(seq);
                }
                if seq > receiver.cum_ack {
                    receiver.ooo.insert(seq);
                } else if seq == receiver.cum_ack {
                    receiver.cum_ack += 1;
                    while receiver.ooo.remove(&receiver.cum_ack) {
                        receiver.cum_ack += 1;
                    }
                }
                let (cum_ack, complete) = (
                    receiver.cum_ack,
                    receiver.last.is_some_and(|last| receiver.cum_ack > last),
                );
                self.answer(
                    key,
                    entropy,
                    Segment::Ack {
                        flow,
                        seq,
                        cum_ack,
                        pullno,
                        pull: true,
                    },
                    nic,
                );
                if complete {
                    self.pacer.waiting.remove(&key);
                }
            }
            Segment::Ack {
                flow,
                cum_ack,
                pullno,
                pull,
                ..
            } => {
                let Some(sender) = self.senders.get(&flow) else {
                    return;
                };
                if cum_ack >= sender.packets {
                    let done = Done {
                        dst: sender.dst,
                        flow,
                        retransmits: sender.retransmits,
                        fct: nic.now() - sender.began,
                    };
                    nic.record(|| done);
                    self.senders.remove(&flow);
                } else if pull {
                    self.pull(flow, pullno, nic);
                }
            }
            Segment::Nack {
                flow,
                seq,
                pullno,
                pull,
            } => {
                let Some(sender) = self.senders.get_mut(&flow) else {
                    return;
                };
                sender.rtx.insert(seq);
                if pull || sender.pulled < sender.pullno {
                    self.pull(flow, pullno, nic);
                }
            }
            Segment::Pull { flow, pullno } => self.pull(flow, pullno, nic),
        }
    }

    /// the pacer's timer: the next flow in turn gets its pull
    fn timer(&mut self, _: (), nic: &mut Nic<Ndp>) {
        self.pacer.armed = false;
        let after = self.pacer.turn.map_or(Bound::Unbounded, Bound::Excluded);
        let waiting = |range| {
            self.pacer
                .waiting
                .range(range)
                .find(|(_, pullno)| !pullno.is_empty())
                .map(|(flow, _)| *flow)
        };
        let Some(flow) = waiting((after, Bound::Unbounded))
            .or_else(|| waiting((Bound::Unbounded, Bound::Unbounded)))
        else {
            return;
        };
        let (Some(pullno), Some(receiver)) = (
            self.pacer
                .waiting
                .get_mut(&flow)
                .and_then(VecDeque::pop_front),
            self.receivers.get_mut(&flow),
        ) else {
            return;
        };
        self.pacer.turn = Some(flow);
        self.pacer.last = nic.now();
        let entropy = receiver.paths.next(&mut self.random);
        self.control(
            flow.0,
            entropy,
            Segment::Pull {
                flow: flow.1,
                pullno,
            },
            nic,
        );
        if self.pacer.waiting.values().any(|pullno| !pullno.is_empty()) {
            self.pacer.armed = true;
            nic.timer(self.config.pull_interval, ());
        }
    }
}
