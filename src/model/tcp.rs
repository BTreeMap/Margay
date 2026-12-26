//! TCP: the loss recovery of NewReno (RFC 5681, RFC 6582) and the RTO of RFC 6298 under
//! every congestion control. `Algorithm` has those written here, Reno and CUBIC, and
//! `CongestionControl` is what another one implements. DCTCP reacts to ECN on top, as its
//! paper has it (Alizadeh et al., SIGCOMM 2010) or as Linux does (`Reduction`).
//! simplified: no handshake, no receive window, no SACK, and every segment but a flow's
//! last is full

mod congestion;
mod cubic;
mod reno;

pub use congestion::{Ack, Algorithm, CongestionControl, Window};
pub use cubic::Cubic;
pub use reno::{Increase, Reno};

use super::directory::HostId;
use super::host::{Flow, Nic, Transport};
use super::packet::{Address, Ecn, Packet, Trimming};
use crate::kernel::{Duration, Time};
use std::collections::BTreeMap;
use std::collections::btree_map::Entry;

#[derive(Clone, Copy, Debug)]
pub struct Config {
    /// payload bytes of a full segment
    pub mss: u32,
    /// header bytes of a segment, and all of an ACK
    pub header: u32,
    /// in segments
    pub initial_window: u32,
    /// also the first RTO
    pub min_rto: Duration,
    pub dctcp: Option<Dctcp>,
    /// delayed ACK (RFC 1122, RFC 5681): the receiver acknowledges every second segment,
    /// and a lone one after this long. keep it below `min_rto`. with DCTCP it also
    /// acknowledges at once when the CE state of arrivals changes (the paper's Figure 10).
    /// `None`: every segment is acknowledged at once
    pub delayed_ack: Option<Duration>,
    /// new segments that may leave at once, whatever cwnd allows. the next leave with the
    /// next ACK. `maxburst_` of ns-2
    pub max_burst: Option<u32>,
    /// each of the first two duplicate ACKs sends a new segment beyond cwnd (RFC 3042)
    pub limited_transmit: bool,
    /// a segment that arrives again is acknowledged again (RFC 9293). such an ACK counts as
    /// a duplicate, so NewReno sends more after it sent something again in vain
    pub ack_again: bool,
    /// traffic class of every packet
    pub class: u8,
}

/// `presets` has the values of the paper, of Linux and of ns-3
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Dctcp {
    /// gain g of the estimate alpha is 2 to the power of minus this
    pub shift_g: u32,
    /// in parts of 1,024. at 1,024 the first reduction halves cwnd, at 0 it changes nothing
    pub initial_alpha: u32,
    pub reduction: Reduction,
    /// in segments, 1 at least
    pub min_cwnd: u32,
}

/// how a DCTCP sender reduces cwnd on ECN
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Reduction {
    /// at once, and cwnd grows again with the next ACK: the paper
    Immediate,
    /// at once, and no growth until everything sent before is acknowledged
    Cwr,
    /// over the RTT that follows, by proportional rate reduction (RFC 6937), and no
    /// growth meanwhile: Linux
    Prr,
}

/// header of a TCP packet. `flow` is `Flow::id`, which is also the entropy value of the
/// flow's packets
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Segment {
    Data {
        flow: u32,
        /// first payload byte carried
        seq: u64,
        len: u32,
        /// when it left the sender, as the timestamp option carries
        ts: Time,
        /// it carries the last byte of the flow
        fin: bool,
    },
    Ack {
        flow: u32,
        /// first byte not yet received
        ack: u64,
        /// `ts` of the segment it acknowledges
        ts_echo: Time,
        /// that segment came with CE
        ece: bool,
    },
}

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Timer {
    Rto {
        flow: u32,
    },
    /// at the receiver of flow `flow` of `src`
    DelayedAck {
        src: Address,
        flow: u32,
    },
}

/// what a sender writes to the trace
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Record {
    CwndReduced {
        flow: u32,
        cause: Cause,
        /// bytes after. for `Reduction::Prr`, where it ends
        cwnd: u64,
    },
    /// the last byte of a flow is acknowledged
    Done {
        dst: HostId,
        flow: u32,
        /// segments sent again
        retransmits: u32,
        /// RTO expirations
        timeouts: u32,
        /// flow completion time: from `Transport::start` to the last ACK at the sender
        fct: Duration,
    },
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Cause {
    /// DCTCP
    Ecn,
    /// three duplicate ACKs: fast retransmit
    DupAcks,
    /// RTO
    Timeout,
}

/// TCP at one host
#[derive(Clone)]
pub struct Tcp<C = Algorithm> {
    config: Config,
    /// what every flow it sends starts with
    congestion: C,
    /// by `Flow::id`
    senders: BTreeMap<u32, Sender<C>>,
    /// by sender and `Flow::id`
    receivers: BTreeMap<(Address, u32), Receiver>,
    /// the flows that have arrived, and their size: what is left to do for one is to
    /// acknowledge its late segments. apart, so that a segment is looked up among the
    /// flows in progress
    arrived: BTreeMap<(Address, u32), u64>,
}

#[derive(Clone, Default)]
struct Receiver {
    rcv_nxt: u64,
    /// out-of-order segments: length by first byte
    ooo: BTreeMap<u64, u32>,
    /// an in-order segment whose ACK is delayed
    delayed: Option<Delayed>,
    /// where the flow ends, once the segment that says so has come
    fin: Option<u64>,
}

#[derive(Clone, Copy)]
struct Delayed {
    ts: Time,
    ce: bool,
    entropy: u32,
    /// when it is acknowledged if no other segment comes
    due: Time,
}

/// names as RFC 793, RFC 5681, RFC 6298 and RFC 6582 have them
#[derive(Clone)]
struct Sender<C> {
    flow: Flow,
    dst: Address,
    began: Time,
    congestion: C,
    snd_una: u64,
    /// below `snd_max` after an RTO: it goes back to `snd_una`
    snd_nxt: u64,
    /// first byte never sent
    snd_max: u64,
    cwnd: u64,
    ssthresh: u64,
    dupacks: u32,
    state: State,
    /// no fast retransmit before `snd_una` reaches this
    recover: u64,
    /// picoseconds, once there is a sample
    srtt_rttvar: Option<(u64, u64)>,
    rto: Duration,
    /// when the RTO expires, if anything is unacknowledged
    rto_at: Option<Time>,
    /// a timer is pending for this time
    timer: Option<Time>,
    dctcp: Alpha,
    retransmits: u32,
    timeouts: u32,
}

/// DCTCP's estimate of the fraction of bytes marked
#[derive(Clone, Default)]
struct Alpha {
    /// in parts of `ONE`
    value: u64,
    /// bytes acknowledged, and those of them with ECE, since alpha last changed
    seen: (u64, u64),
    /// bytes counted when a duplicate ACK said that they arrived, not acknowledged yet
    ahead: u64,
    /// alpha changes when `snd_una` passes this
    window_end: u64,
    /// no reduction for ECN before `snd_una` passes this
    cwr_end: u64,
}

/// one at a time. after Linux's congestion states
#[derive(Clone)]
enum State {
    Open,
    /// ECN reduced cwnd, and what was sent before is not all acknowledged: no growth
    Cwr,
    /// the same, with cwnd still on its way down
    Prr(Prr),
    /// fast recovery: `snd_nxt` when the loss was found
    Recovery(u64),
}

/// RFC 6937
#[derive(Clone)]
struct Prr {
    /// where cwnd ends
    ssthresh: u64,
    /// cwnd when it started
    prior_cwnd: u64,
    /// bytes acknowledged, and bytes sent, since it started
    prr_delivered: u64,
    prr_out: u64,
}

const ONE: u64 = 1 << 20;
/// RFC 6298 lets the RTO stop growing at a minute
const MAX_RTO: Duration = Duration::from_s(60);

impl Config {
    /// 1,500 byte packets, an initial window of 2 segments, no delayed ACK
    pub const fn new(min_rto: Duration, dctcp: Option<Dctcp>) -> Config {
        Config {
            mss: 1_460,
            header: 40,
            initial_window: 2,
            min_rto,
            dctcp,
            delayed_ack: None,
            max_burst: None,
            limited_transmit: false,
            ack_again: true,
            class: 0,
        }
    }
}

impl<C: CongestionControl> Tcp<C> {
    /// every flow it sends starts with a copy of `congestion`
    pub fn new(config: Config, congestion: C) -> Tcp<C> {
        assert!(
            config.mss > 0 && config.initial_window > 0,
            "a flow must send at once"
        );
        Tcp {
            config,
            congestion,
            senders: BTreeMap::new(),
            receivers: BTreeMap::new(),
            arrived: BTreeMap::new(),
        }
    }

    /// in bytes, of a flow it sends
    pub fn cwnd(&self, flow: u32) -> Option<u64> {
        Some(self.senders.get(&flow)?.cwnd)
    }

    /// the congestion control of a flow it sends
    pub fn congestion(&self, flow: u32) -> Option<&C> {
        Some(&self.senders.get(&flow)?.congestion)
    }

    /// DCTCP's alpha of a flow it sends, in parts of 2^20
    pub fn alpha(&self, flow: u32) -> Option<u64> {
        Some(self.senders.get(&flow)?.dctcp.value)
    }

    /// bytes of a flow it sends that are acknowledged
    pub fn snd_una(&self, flow: u32) -> Option<u64> {
        Some(self.senders.get(&flow)?.snd_una)
    }

    /// whether a flow it sends is in fast recovery
    pub fn in_recovery(&self, flow: u32) -> Option<bool> {
        let sender = self.senders.get(&flow)?;
        Some(matches!(sender.state, State::Recovery(_)))
    }
}

/// to the sender of the segments that came from `src` with `entropy`
fn send_ack<C: CongestionControl>(
    config: &Config,
    (src, entropy): (Address, u32),
    ack: Segment,
    nic: &mut impl Nic<Tcp<C>>,
) {
    let packet = Packet {
        dst: src,
        src: nic.address(0),
        bytes: config.header,
        entropy,
        rank: 0,
        class: config.class,
        ecn: Ecn::NotEct,
        trim: Trimming::Never,
        header: ack,
    };
    nic.send(0, packet);
}

impl<C: CongestionControl> Tcp<C> {
    fn on_data<N: Nic<Tcp<C>>>(&mut self, packet: Packet<Segment>, nic: &mut N) {
        let Segment::Data {
            flow,
            seq,
            len,
            ts,
            fin,
        } = packet.header
        else {
            return;
        };
        let (config, key) = (&self.config, (packet.src, flow));
        let send_ack = |nic: &mut N, ack, ts_echo, ece| {
            let ack = Segment::Ack {
                flow,
                ack,
                ts_echo,
                ece,
            };
            send_ack(config, (packet.src, packet.entropy), ack, nic);
        };
        let ce = packet.ecn == Ecn::Ce;
        let receiver = match self.receivers.entry(key) {
            Entry::Occupied(known) => known.into_mut(),
            Entry::Vacant(new) => match self.arrived.get(&key) {
                Some(size) => return send_ack(nic, *size, ts, ce),
                None => new.insert(Receiver::default()),
            },
        };
        let before = receiver.rcv_nxt;
        if !config.ack_again && seq + u64::from(len) < before {
            return;
        }
        let known = receiver.fin == Some(before);
        if fin {
            receiver.fin = Some(seq + u64::from(len));
        }
        let in_order = seq == before && receiver.ooo.is_empty();
        if seq > before {
            receiver.ooo.insert(seq, len);
        } else if seq + u64::from(len) > before {
            receiver.rcv_nxt = seq + u64::from(len);
            while let Some((first, len)) = receiver.ooo.pop_first() {
                if first > receiver.rcv_nxt {
                    receiver.ooo.insert(first, len);
                    break;
                }
                receiver.rcv_nxt = receiver.rcv_nxt.max(first + u64::from(len));
            }
        }
        let rcv_nxt = receiver.rcv_nxt;
        // DCTCP: the delayed ACK goes out with its own ECE if this segment's CE differs
        let first = match receiver.delayed.take() {
            Some(delayed) if delayed.ce != ce => {
                send_ack(nic, before, delayed.ts, delayed.ce);
                None
            }
            delayed => delayed,
        };
        match (config.delayed_ack, in_order, first) {
            // the first of a pair waits for the second
            (Some(wait), true, None) => {
                receiver.delayed = Some(Delayed {
                    ts,
                    ce,
                    entropy: packet.entropy,
                    due: nic.now() + wait,
                });
                let src = packet.src;
                nic.timer(wait, Timer::DelayedAck { src, flow });
            }
            // the second acknowledges both. out of order, every segment is acknowledged at once
            (_, _, first) => send_ack(nic, rcv_nxt, first.map_or(ts, |first| first.ts), ce),
        }
        if receiver.fin == Some(rcv_nxt) {
            if receiver.delayed.is_none() {
                self.receivers.remove(&key);
                self.arrived.insert(key, rcv_nxt);
            }
            if !known && let Some(src) = nic.directory().host(packet.src) {
                nic.received(src, flow);
            }
        }
    }
}

impl<C: CongestionControl> Sender<C> {
    fn new(config: &Config, congestion: C, (flow, dst): (Flow, Address), began: Time) -> Sender<C> {
        Sender {
            flow,
            dst,
            began,
            congestion,
            snd_una: 0,
            snd_nxt: 0,
            snd_max: 0,
            cwnd: u64::from(config.initial_window) * u64::from(config.mss),
            ssthresh: u64::MAX,
            dupacks: 0,
            state: State::Open,
            recover: 0,
            srtt_rttvar: None,
            rto: config.min_rto,
            rto_at: None,
            timer: None,
            dctcp: Alpha {
                value: config.dctcp.map_or(0, |dctcp| {
                    u64::from(dctcp.initial_alpha.min(1_024)) * ONE / 1_024
                }),
                ..Alpha::default()
            },
            retransmits: 0,
            timeouts: 0,
        }
    }

    fn packet(&self, config: &Config, seq: u64, nic: &impl Nic<Tcp<C>>) -> Packet<Segment> {
        let len = u64::from(config.mss).min(self.flow.size - seq) as u32;
        Packet {
            dst: self.dst,
            src: nic.address(0),
            bytes: len + config.header,
            entropy: self.flow.id,
            rank: 0,
            class: config.class,
            ecn: match config.dctcp {
                Some(_) => Ecn::Ect,
                None => Ecn::NotEct,
            },
            trim: Trimming::Never,
            header: Segment::Data {
                flow: self.flow.id,
                seq,
                len,
                ts: nic.now(),
                fin: seq + u64::from(len) == self.flow.size,
            },
        }
    }

    /// sends what cwnd allows
    fn fill(&mut self, config: &Config, nic: &mut impl Nic<Tcp<C>>) {
        let mut burst = config.max_burst.unwrap_or(u32::MAX);
        while let Some(end) = self.next_end(config)
            && end <= self.snd_una + self.cwnd
            && burst > 0
        {
            self.send_until(end, config, nic);
            burst -= 1;
        }
        self.arm_rto(nic);
    }

    /// where the segment at `snd_nxt` ends, if there is one
    fn next_end(&self, config: &Config) -> Option<u64> {
        let end = (self.snd_nxt + u64::from(config.mss)).min(self.flow.size);
        (end > self.snd_nxt).then_some(end)
    }

    fn send_until(&mut self, end: u64, config: &Config, nic: &mut impl Nic<Tcp<C>>) {
        self.retransmits += u32::from(self.snd_nxt < self.snd_max);
        nic.send(0, self.packet(config, self.snd_nxt, nic));
        if let State::Prr(prr) = &mut self.state {
            prr.prr_out += end - self.snd_nxt;
        }
        (self.snd_nxt, self.snd_max) = (end, self.snd_max.max(end));
    }

    fn retransmit(&mut self, config: &Config, nic: &mut impl Nic<Tcp<C>>) {
        self.retransmits += 1;
        nic.send(0, self.packet(config, self.snd_una, nic));
    }

    /// keeps a timer pending for `rto_at` while anything is unacknowledged
    fn arm_rto(&mut self, nic: &mut impl Nic<Tcp<C>>) {
        if self.snd_una == self.snd_max {
            self.rto_at = None;
        } else if self.rto_at.is_none() {
            self.rto_at = Some(nic.now() + self.rto);
        }
        let Some(deadline) = self.rto_at else {
            return;
        };
        if self.timer.is_none_or(|timer| timer > deadline) {
            self.timer = Some(deadline);
            let flow = self.flow.id;
            nic.timer(deadline - nic.now(), Timer::Rto { flow });
        }
    }

    /// RFC 6298, in picoseconds
    fn rtt_sample(&mut self, rtt: u64, min_rto: Duration) {
        let (srtt, rttvar) = match self.srtt_rttvar {
            None => (rtt, rtt / 2),
            Some((srtt, rttvar)) => ((srtt * 7 + rtt) / 8, (rttvar * 3 + srtt.abs_diff(rtt)) / 4),
        };
        self.srtt_rttvar = Some((srtt, rttvar));
        self.rto = Duration::from_ps(srtt + rttvar * 4).max(min_rto);
    }

    /// DCTCP: counts ECE over a window of data, then updates alpha. reduces cwnd on ECE,
    /// once per window. `acked`: bytes this ACK is the first to tell of
    fn ecn_echo(
        &mut self,
        config: &Config,
        dctcp: Dctcp,
        acked: u64,
        ece: bool,
        nic: &mut impl Nic<Tcp<C>>,
    ) {
        let (alpha, shift_g) = (&mut self.dctcp, dctcp.shift_g);
        alpha.seen.0 += acked;
        alpha.seen.1 += if ece { acked } else { 0 };
        if self.snd_una > alpha.window_end && alpha.seen.0 > 0 {
            let fraction = alpha.seen.1 * ONE / alpha.seen.0;
            alpha.value = alpha.value - (alpha.value >> shift_g) + (fraction >> shift_g);
            (alpha.seen, alpha.window_end) = ((0, 0), self.snd_max);
        }
        if ece && self.snd_una > alpha.cwr_end && !matches!(self.state, State::Recovery(_)) {
            alpha.cwr_end = self.snd_max;
            let reduced = self.cwnd - (self.cwnd * alpha.value / ONE) / 2;
            let mss = u64::from(config.mss);
            let window = Window {
                cwnd: self.cwnd,
                ssthresh: self.ssthresh,
            };
            let flight = self.snd_max - self.snd_una;
            self.congestion.reduce(Cause::Ecn, &window, flight, mss);
            let min_cwnd = u64::from(dctcp.min_cwnd.max(1)) * mss;
            if dctcp.reduction == Reduction::Prr {
                self.ssthresh = reduced.max(min_cwnd);
                self.state = State::Prr(Prr {
                    ssthresh: self.ssthresh,
                    prior_cwnd: self.cwnd,
                    prr_delivered: 0,
                    prr_out: 0,
                });
                self.prr(acked, mss);
            } else {
                self.cwnd = reduced.max(min_cwnd);
                self.ssthresh = self.cwnd;
                if dctcp.reduction == Reduction::Cwr {
                    self.state = State::Cwr;
                }
            }
            let (flow, cause, cwnd) = (self.flow.id, Cause::Ecn, self.ssthresh);
            nic.record(|| Record::CwndReduced { flow, cause, cwnd });
        }
    }

    /// RFC 6937 on an ACK of `acked` bytes during a reduction. Linux's
    /// tcp_cwnd_reduction, in bytes
    fn prr(&mut self, acked: u64, mss: u64) {
        let State::Prr(prr) = &mut self.state else {
            return;
        };
        prr.prr_delivered += acked;
        let flight = self.snd_max - self.snd_una;
        let may = if flight > prr.ssthresh {
            let share = (prr.prr_delivered * prr.ssthresh).div_ceil(prr.prior_cwnd);
            share.saturating_sub(prr.prr_out)
        } else {
            let behind = prr.prr_delivered.saturating_sub(prr.prr_out).max(acked) + mss;
            behind.min(prr.ssthresh - flight)
        };
        // the first ACK always lets a segment out
        let may = if prr.prr_out == 0 { may.max(mss) } else { may };
        self.cwnd = flight + may;
    }

    /// ssthresh from the congestion control, for a loss found by `cause`
    fn reduced(&mut self, cause: Cause, mss: u64) -> u64 {
        let window = Window {
            cwnd: self.cwnd,
            ssthresh: self.ssthresh,
        };
        let flight = self.snd_max - self.snd_una;
        self.congestion.reduce(cause, &window, flight, mss)
    }

    fn on_ack(&mut self, config: &Config, header: Segment, nic: &mut impl Nic<Tcp<C>>) -> bool {
        let Segment::Ack {
            ack, ts_echo, ece, ..
        } = header
        else {
            return false;
        };
        let mss = u64::from(config.mss);
        if ack > self.snd_una {
            let acked = ack - self.snd_una;
            (self.snd_una, self.snd_nxt) = (ack, self.snd_nxt.max(ack));
            self.rto_at = None;
            self.rtt_sample((nic.now() - ts_echo).as_ps(), config.min_rto);
            match self.state {
                // full ACK: recovery ends
                State::Recovery(found) if ack >= found => {
                    self.cwnd = self.ssthresh.min(self.snd_max - self.snd_una + mss);
                    (self.state, self.dupacks) = (State::Open, 0);
                }
                // partial ACK: one more segment was lost
                State::Recovery(_) => {
                    self.cwnd = self.cwnd.saturating_sub(acked) + mss;
                    self.retransmit(config, nic);
                }
                _ => {
                    self.dupacks = 0;
                    // everything sent before the reduction is acknowledged
                    let cwr_done = ack > self.dctcp.cwr_end;
                    if let (State::Prr(prr), true) = (&self.state, cwr_done) {
                        self.cwnd = prr.ssthresh;
                    }
                    if cwr_done {
                        self.state = State::Open;
                    }
                    self.prr(acked, mss);
                    // Linux starts the next reduction before it would grow cwnd
                    let uses_prr = |dctcp: Dctcp| dctcp.reduction == Reduction::Prr;
                    let reduce_again = ece && cwr_done && config.dctcp.is_some_and(uses_prr);
                    let frozen = !matches!(self.state, State::Open) || reduce_again;
                    if !frozen {
                        let mut window = Window {
                            cwnd: self.cwnd,
                            ssthresh: self.ssthresh,
                        };
                        let ack = Ack {
                            now: nic.now(),
                            mss,
                            acked,
                            srtt: Duration::from_ps(self.srtt_rttvar.map_or(0, |(srtt, _)| srtt)),
                        };
                        self.congestion.on_ack(&mut window, &ack);
                        (self.cwnd, self.ssthresh) = (window.cwnd, window.ssthresh);
                    }
                }
            }
            if let Some(dctcp) = config.dctcp {
                let counted = acked.min(self.dctcp.ahead);
                self.dctcp.ahead -= counted;
                self.ecn_echo(config, dctcp, acked - counted, ece, nic);
            }
        } else if ack == self.snd_una && self.snd_una < self.snd_max {
            // it says that one segment has arrived, and whether with CE, as any ACK does
            if let Some(dctcp) = config.dctcp {
                self.dctcp.ahead += mss;
                self.ecn_echo(config, dctcp, mss, ece, nic);
            }
            self.dupacks += 1;
            if matches!(self.state, State::Recovery(_)) {
                self.cwnd += mss;
            } else if self.dupacks == 3 && self.snd_una >= self.recover {
                self.ssthresh = self.reduced(Cause::DupAcks, mss);
                self.cwnd = self.ssthresh + 3 * mss;
                (self.state, self.recover) = (State::Recovery(self.snd_max), self.snd_max);
                let (flow, cause, cwnd) = (self.flow.id, Cause::DupAcks, self.ssthresh);
                nic.record(|| Record::CwndReduced { flow, cause, cwnd });
                self.retransmit(config, nic);
            } else if config.limited_transmit
                && self.dupacks < 3
                && let Some(end) = self.next_end(config)
            {
                self.send_until(end, config, nic);
            }
        }
        self.fill(config, nic);
        self.snd_una == self.flow.size
    }

    /// a timer fired. if the RTO has expired: back to `snd_una` with a cwnd of one
    /// segment, and twice the RTO
    fn on_timer(&mut self, config: &Config, nic: &mut impl Nic<Tcp<C>>) {
        if self.timer.is_some_and(|timer| timer <= nic.now()) {
            self.timer = None;
        }
        if self.rto_at.is_some_and(|deadline| deadline <= nic.now()) {
            let mss = u64::from(config.mss);
            self.timeouts += 1;
            self.ssthresh = self.reduced(Cause::Timeout, mss);
            self.cwnd = mss;
            (self.state, self.dupacks, self.recover) = (State::Open, 0, self.snd_max);
            self.snd_nxt = self.snd_una;
            self.rto = (self.rto * 2).min(MAX_RTO);
            self.rto_at = None;
            let (flow, cause, cwnd) = (self.flow.id, Cause::Timeout, self.cwnd);
            nic.record(|| Record::CwndReduced { flow, cause, cwnd });
        }
        self.fill(config, nic);
    }
}

impl<C: CongestionControl> Transport for Tcp<C> {
    type Header = Segment;
    type Timer = Timer;
    type Record = Record;

    fn start<N: Nic<Tcp<C>>>(&mut self, flow: Flow, nic: &mut N) {
        let dst = (nic.directory().address(flow.dst, 0))
            .unwrap_or_else(|| panic!("a flow to host {}, which is not there", flow.dst.0));
        let congestion = self.congestion.clone();
        let mut sender = Sender::new(&self.config, congestion, (flow, dst), nic.now());
        sender.fill(&self.config, nic);
        self.senders.insert(flow.id, sender);
    }

    fn receive<N: Nic<Tcp<C>>>(&mut self, _: u32, packet: Packet<Segment>, nic: &mut N) {
        match packet.header {
            Segment::Data { .. } => self.on_data(packet, nic),
            ack @ Segment::Ack { flow, .. } => {
                let Some(sender) = self.senders.get_mut(&flow) else {
                    return;
                };
                if sender.on_ack(&self.config, ack, nic) {
                    let done = Record::Done {
                        dst: sender.flow.dst,
                        flow,
                        retransmits: sender.retransmits,
                        timeouts: sender.timeouts,
                        fct: nic.now() - sender.began,
                    };
                    nic.record(|| done);
                    nic.sent(sender.flow);
                    self.senders.remove(&flow);
                }
            }
        }
    }

    fn timer<N: Nic<Tcp<C>>>(&mut self, timer: Timer, nic: &mut N) {
        match timer {
            Timer::Rto { flow } => {
                if let Some(sender) = self.senders.get_mut(&flow) {
                    sender.on_timer(&self.config, nic);
                }
            }
            Timer::DelayedAck { src, flow } => {
                let Entry::Occupied(mut receiver) = self.receivers.entry((src, flow)) else {
                    return;
                };
                let due = |delayed: &Delayed| delayed.due <= nic.now();
                let Receiver { rcv_nxt, fin, .. } = *receiver.get();
                // a timer for a segment acknowledged since is left to fire
                if let Some(delayed) = receiver.get_mut().delayed.take_if(|delayed| due(delayed)) {
                    let ack = Segment::Ack {
                        flow,
                        ack: rcv_nxt,
                        ts_echo: delayed.ts,
                        ece: delayed.ce,
                    };
                    send_ack(&self.config, (src, delayed.entropy), ack, nic);
                    if fin == Some(rcv_nxt) {
                        receiver.remove();
                        self.arrived.insert((src, flow), rcv_nxt);
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::kernel::Sequential;
    use crate::model::{Arrivals, Link, Loss, Network, Queue, Speed};

    const SEGMENT: u64 = 1_460;

    /// a sender with nine segments unacknowledged and its window on the way down to seven
    fn nine_to_seven() -> Sender<Algorithm> {
        let config = Config::new(Duration::from_ms(10), None);
        let flow = Flow {
            dst: HostId(0),
            id: 0,
            size: u64::MAX,
        };
        let dst = Address { switch: 0, port: 0 };
        let mut sender = Sender::new(&config, Algorithm::RENO, (flow, dst), Time::ZERO);
        (sender.cwnd, sender.snd_max) = (9 * SEGMENT, 9 * SEGMENT);
        sender.state = State::Prr(Prr {
            ssthresh: 7 * SEGMENT,
            prior_cwnd: 9 * SEGMENT,
            prr_delivered: 0,
            prr_out: 0,
        });
        sender
    }

    /// one segment is acknowledged, and what the window then allows is sent, as `fill` would
    fn acknowledge(sender: &mut Sender<Algorithm>) -> u64 {
        sender.snd_una += SEGMENT;
        sender.prr(SEGMENT, SEGMENT);
        let sent = (sender.snd_una + sender.cwnd - sender.snd_max) / SEGMENT;
        sender.snd_max += sent * SEGMENT;
        if let State::Prr(prr) = &mut sender.state {
            prr.prr_out += sent * SEGMENT;
        }
        sent
    }

    /// RFC 6937 by hand, nine segments to seven. the first acknowledgement lets one segment
    /// out. after the second, 7/9 of 2,920 bytes is 2,271.1, so 2,272 may have left and
    /// 1,460 have: 812 more, not a segment. the third finds seven unacknowledged, which is
    /// the target, and from then on every acknowledgement lets one out
    #[test]
    fn a_window_comes_down_in_step_with_what_is_acknowledged() {
        let mut sender = nine_to_seven();
        assert_eq!(acknowledge(&mut sender), 1);
        assert_eq!(sender.cwnd, 9 * SEGMENT);
        assert_eq!(acknowledge(&mut sender), 0);
        assert_eq!(sender.cwnd, 8 * SEGMENT + 812);
        assert_eq!(acknowledge(&mut sender), 0);
        assert_eq!(sender.cwnd, 7 * SEGMENT);
        for _ in 0..5 {
            assert_eq!(acknowledge(&mut sender), 1);
            assert_eq!(sender.cwnd, 7 * SEGMENT);
        }
    }

    /// below the target a window catches up by what was acknowledged and not yet sent for,
    /// or by this acknowledgement if that is more, and one segment: never all at once
    #[test]
    fn a_window_below_its_target_catches_up_slowly() {
        // five of the nine are acknowledged at once and nothing was sent: four are left,
        // three short of seven
        let mut sender = nine_to_seven();
        sender.snd_una = 5 * SEGMENT;
        sender.prr(5 * SEGMENT, SEGMENT);
        assert_eq!(sender.cwnd, 7 * SEGMENT);
        // three unacknowledged, and as much was sent as acknowledged. one more is
        // acknowledged: one for it and one more may leave, not the four it is short
        let mut sender = nine_to_seven();
        sender.snd_una = 6 * SEGMENT;
        if let State::Prr(prr) = &mut sender.state {
            (prr.prr_delivered, prr.prr_out) = (2 * SEGMENT, 3 * SEGMENT);
        }
        sender.prr(SEGMENT, SEGMENT);
        assert_eq!(sender.cwnd, 3 * SEGMENT + 2 * SEGMENT);
    }
    /// 50 flows one after another, and with delayed ACKs, whose last ACK comes once the
    /// flow has arrived: no flow is left among those in progress, at either end
    #[test]
    fn flows_that_have_ended_are_not_in_progress() {
        for delayed_ack in [None, Some(Duration::from_us(100))] {
            let link = Link {
                speed: Speed::gbps(100),
                preamble: 8,
                ifg: 12,
                delay: Duration::from_ns(10),
                loss: Loss::None,
            };
            let queue = [Queue::new(1 << 20)];
            let config = Config {
                delayed_ack,
                ..Config::new(Duration::from_ms(1), None)
            };
            let mut network = Network::new(1);
            let switch = network.switch(Duration::ZERO);
            let hosts = [0, 1].map(|_| {
                let tcp = Tcp::new(config, Algorithm::RENO);
                network
                    .host(switch, link, (&queue, &queue), tcp, Arrivals)
                    .unwrap()
            });
            for id in 0..50 {
                let flow = Flow {
                    dst: hosts[1],
                    id,
                    size: 1_000 * u64::from(id + 1),
                };
                let at = Time::ZERO + Duration::from_us(500) * u64::from(id);
                network.start(at, hosts[0], flow).unwrap();
            }
            let built = network.build().unwrap();
            let mut run = Sequential::new(built.inputs);
            run.run(Time::MAX, &mut ()).unwrap();
            let [sender, receiver] = [0, 1].map(|host| run.node(built.hosts[host]).host().unwrap());
            assert_eq!(sender.unfinished(), 0);
            assert!(sender.transport().senders.is_empty());
            assert!(receiver.transport().receivers.is_empty());
            assert_eq!(receiver.transport().arrived.len(), 50);
        }
    }
}
