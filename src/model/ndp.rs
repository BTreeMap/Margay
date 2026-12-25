//! NDP (Handley et al., SIGCOMM 2017), as htsim models it under its strategy
//! `perm`. a sender puts a first window on the wire and then one packet for
//! each pull. a receiver acknowledges every packet, asks again for one that
//! arrives trimmed, and paces its pulls at the rate of its link, a flow at a
//! time in turn. each packet takes the next path of a shuffled list.
//! as there: no retransmission timer, so a packet whose header is lost too is
//! lost for good

use super::frame::{Address, Ecn, Frame};
use super::host::{Nic, Transport};
use super::random::Random;
use crate::kernel::{Duration, Time};
use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::ops::Bound;

/// the numbers of one NDP network
#[derive(Clone, Copy, Debug)]
pub struct Config {
    /// payload of a packet
    pub packet: u32,
    /// headers of a packet, and all of an acknowledgement or a pull
    pub header: u32,
    /// packets sent before the first pull
    pub window: u32,
    /// time between two pulls of a receiver
    pub pull_gap: Duration,
    /// class of data at ports. control goes in class 0
    pub class: u8,
}

impl Config {
    /// htsim's: 9,000 byte packets, 64 byte headers, a window of 15, pulls at 99% of the line
    pub fn htsim(byte: Duration) -> Config {
        let pull_gap = Duration::from_ps(byte.as_ps() * (9_000 + 64) * 100 / 99);
        Config {
            packet: 9_000,
            header: 64,
            window: 15,
            pull_gap,
            class: 1,
        }
    }
}

/// a message to send
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct Flow {
    /// receiver
    pub to: Address,
    /// number of the flow at its sender
    pub id: u32,
    /// payload
    pub bytes: u64,
    /// paths to the receiver, named 0 to `paths - 1` by the entropy of a frame
    pub paths: u32,
}

/// header of an NDP frame. `flow` is the number of the flow at its sender
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Segment {
    /// a packet of a flow
    Data {
        /// its flow
        flow: u32,
        /// its place in the flow, from 0
        number: u32,
        /// no packet follows it
        last: bool,
        /// paths back to the sender, for the answers
        paths: u32,
    },
    /// a packet arrived whole
    Ack {
        /// its flow
        flow: u32,
        /// the packet
        number: u32,
        /// every packet before this one has arrived
        through: u32,
        /// packets the receiver has asked for beyond the first window
        pulls: u32,
        /// the sender may act on `pulls` now
        pull: bool,
    },
    /// a packet arrived without its payload
    Nack {
        /// its flow
        flow: u32,
        /// the packet
        number: u32,
        /// as in an acknowledgement
        pulls: u32,
        /// as in an acknowledgement
        pull: bool,
    },
    /// the sender may act on `pulls`
    Pull {
        /// its flow
        flow: u32,
        /// as in an acknowledgement
        pulls: u32,
    },
}

/// written by a sender when its flow is acknowledged in full
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Done {
    /// receiver
    pub to: Address,
    /// number of the flow at its sender
    pub flow: u32,
    /// packets sent a second time or more
    pub again: u32,
    /// from the start of the flow to its last acknowledgement
    pub took: Duration,
}

/// NDP at one host: its flows out, its flows in, and the pacer of its pulls
#[derive(Clone)]
pub struct Ndp {
    config: Config,
    random: Random,
    sending: BTreeMap<u32, Sender>,
    receiving: BTreeMap<(Address, u32), Receiver>,
    pacer: Pacer,
}

#[derive(Clone)]
struct Sender {
    to: Address,
    packets: u32,
    sent: u32,
    /// asked for again, not yet sent again
    again: BTreeSet<u32>,
    sent_again: u32,
    /// highest count of pulls heard of, and how many are used
    pulls: u32,
    pulled: u32,
    walk: Walk,
    began: Time,
}

#[derive(Clone)]
struct Receiver {
    /// all packets before this one have arrived
    through: u32,
    beyond: BTreeSet<u32>,
    pulls: u32,
    last: Option<u32>,
    walk: Walk,
}

/// the paths to one host, each used once before any is used again
#[derive(Clone)]
struct Walk {
    order: Vec<u32>,
    at: usize,
}

#[derive(Clone)]
struct Pacer {
    last: Time,
    armed: bool,
    /// per flow in: the pulls not yet sent
    waiting: BTreeMap<(Address, u32), VecDeque<u32>>,
    /// flow whose pull went last
    turn: Option<(Address, u32)>,
}

impl Walk {
    fn new(paths: u32, random: &mut Random) -> Walk {
        let mut walk = Walk {
            order: (0..paths.max(1)).collect(),
            at: 0,
        };
        walk.shuffle(random);
        walk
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
            sending: BTreeMap::new(),
            receiving: BTreeMap::new(),
            pacer,
        }
    }

    fn control(&mut self, to: Address, entropy: u32, header: Segment, nic: &mut Nic<Ndp>) {
        let frame = Frame {
            to,
            from: nic.address(),
            bytes: self.config.header,
            entropy,
            class: 0,
            ecn: Ecn::No,
            trimmable: false,
            trimmed: false,
            header,
        };
        nic.send(frame);
    }

    /// sends an acknowledgement, with the pull if the pacer lets one go now
    fn answer(
        &mut self,
        flow: (Address, u32),
        entropy: u32,
        mut header: Segment,
        nic: &mut Nic<Ndp>,
    ) {
        let (Segment::Ack { pulls, pull, .. } | Segment::Nack { pulls, pull, .. }) = &mut header
        else {
            return;
        };
        let since = nic.now() - self.pacer.last;
        let idle = self.pacer.waiting.values().all(VecDeque::is_empty);
        if idle && since >= self.config.pull_gap {
            self.pacer.last = nic.now();
        } else {
            if idle && !self.pacer.armed {
                self.pacer.armed = true;
                nic.wake(self.config.pull_gap - since, ());
            }
            self.pacer
                .waiting
                .entry(flow)
                .or_default()
                .push_back(*pulls);
            // the pull carries the count. this answer must not: its sender would run ahead
            (*pulls, *pull) = (0, false);
        }
        self.control(flow.0, entropy, header, nic);
    }

    /// uses the pulls a sender has heard of: a packet asked for again first, else a new one
    fn pull(&mut self, flow: u32, heard: u32, nic: &mut Nic<Ndp>) {
        let Ndp {
            config,
            random,
            sending,
            ..
        } = self;
        let Some(sender) = sending.get_mut(&flow) else {
            return;
        };
        sender.pulls = sender.pulls.max(heard);
        while sender.pulled < sender.pulls && sender.send(flow, config, random, nic) {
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
        let number = match self.again.pop_first() {
            Some(number) => {
                self.sent_again += 1;
                number
            }
            None if self.sent < self.packets => {
                self.sent += 1;
                self.sent - 1
            }
            None => return false,
        };
        let frame = Frame {
            to: self.to,
            from: nic.address(),
            bytes: config.packet + config.header,
            entropy: self.walk.next(random),
            class: config.class,
            ecn: Ecn::No,
            trimmable: true,
            trimmed: false,
            header: Segment::Data {
                flow,
                number,
                last: number + 1 == self.packets,
                paths: self.walk.order.len() as u32,
            },
        };
        nic.send(frame);
        true
    }
}

impl Transport for Ndp {
    type Header = Segment;
    type Wake = ();
    type Start = Flow;
    type Record = Done;

    fn start(&mut self, flow: Flow, nic: &mut Nic<Ndp>) {
        let packets = flow.bytes.div_ceil(u64::from(self.config.packet)) as u32;
        let mut sender = Sender {
            to: flow.to,
            packets,
            sent: 0,
            again: BTreeSet::new(),
            sent_again: 0,
            pulls: 0,
            pulled: 0,
            walk: Walk::new(flow.paths, &mut self.random),
            began: nic.now(),
        };
        for _ in 0..self.config.window.min(packets) {
            sender.send(flow.id, &self.config, &mut self.random, nic);
        }
        self.sending.insert(flow.id, sender);
    }

    fn receive(&mut self, frame: Frame<Segment>, nic: &mut Nic<Ndp>) {
        match frame.header {
            Segment::Data {
                flow,
                number,
                last,
                paths,
            } => {
                let key = (frame.from, flow);
                let random = &mut self.random;
                let receiver = self.receiving.entry(key).or_insert_with(|| Receiver {
                    through: 0,
                    beyond: BTreeSet::new(),
                    pulls: 0,
                    last: None,
                    walk: Walk::new(paths, random),
                });
                receiver.pulls += 1;
                let (pulls, entropy) = (receiver.pulls, receiver.walk.next(&mut self.random));
                if frame.trimmed {
                    let nack = Segment::Nack {
                        flow,
                        number,
                        pulls,
                        pull: true,
                    };
                    return self.answer(key, entropy, nack, nic);
                }
                if last {
                    receiver.last = Some(number);
                }
                if number > receiver.through {
                    receiver.beyond.insert(number);
                } else if number == receiver.through {
                    receiver.through += 1;
                    while receiver.beyond.remove(&receiver.through) {
                        receiver.through += 1;
                    }
                }
                let (through, complete) = (
                    receiver.through,
                    receiver.last.is_some_and(|last| receiver.through > last),
                );
                self.answer(
                    key,
                    entropy,
                    Segment::Ack {
                        flow,
                        number,
                        through,
                        pulls,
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
                through,
                pulls,
                pull,
                ..
            } => {
                let Some(sender) = self.sending.get(&flow) else {
                    return;
                };
                if through >= sender.packets {
                    let done = Done {
                        to: sender.to,
                        flow,
                        again: sender.sent_again,
                        took: nic.now() - sender.began,
                    };
                    nic.record(|| done);
                    self.sending.remove(&flow);
                } else if pull {
                    self.pull(flow, pulls, nic);
                }
            }
            Segment::Nack {
                flow,
                number,
                pulls,
                pull,
            } => {
                let Some(sender) = self.sending.get_mut(&flow) else {
                    return;
                };
                sender.again.insert(number);
                if pull || sender.pulled < sender.pulls {
                    self.pull(flow, pulls, nic);
                }
            }
            Segment::Pull { flow, pulls } => self.pull(flow, pulls, nic),
        }
    }

    /// the pacer's timer: the next flow in turn gets its pull
    fn wake(&mut self, _: (), nic: &mut Nic<Ndp>) {
        self.pacer.armed = false;
        let after = self.pacer.turn.map_or(Bound::Unbounded, Bound::Excluded);
        let waiting = |range| {
            self.pacer
                .waiting
                .range(range)
                .find(|(_, pulls)| !pulls.is_empty())
                .map(|(flow, _)| *flow)
        };
        let Some(flow) = waiting((after, Bound::Unbounded))
            .or_else(|| waiting((Bound::Unbounded, Bound::Unbounded)))
        else {
            return;
        };
        let (Some(pulls), Some(receiver)) = (
            self.pacer
                .waiting
                .get_mut(&flow)
                .and_then(VecDeque::pop_front),
            self.receiving.get_mut(&flow),
        ) else {
            return;
        };
        self.pacer.turn = Some(flow);
        self.pacer.last = nic.now();
        let entropy = receiver.walk.next(&mut self.random);
        self.control(
            flow.0,
            entropy,
            Segment::Pull {
                flow: flow.1,
                pulls,
            },
            nic,
        );
        if self.pacer.waiting.values().any(|pulls| !pulls.is_empty()) {
            self.pacer.armed = true;
            nic.wake(self.config.pull_gap, ());
        }
    }
}
