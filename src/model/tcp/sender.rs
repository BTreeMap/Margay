//! the sending end of a flow

use super::board::{Board, News};
use super::congestion::{Ack, CaState, CongestionControl, Delivery, LostSegment, Window};
use super::{Cause, Config, Dctcp, Record, Recovery, Reduction, Segment, Tcp, Timer};
use crate::kernel::{Duration, Time};
use crate::model::directory::HostId;
use crate::model::host::{Flow, Nic};
use crate::model::packet::{Address, Ecn, Packet, Trim};
use crate::model::rate::Rate;
use std::ops::Range;

/// names as RFC 793, RFC 5681, RFC 6298, RFC 6582 and RFC 8985 have them
#[derive(Clone)]
pub(super) struct Sender<C> {
    pub flow: Flow,
    dst: Address,
    pub began: Time,
    pub congestion: C,
    pub snd_una: u64,
    /// next to leave. NewReno sets it back to `snd_una` after an RTO. unused with RACK
    snd_nxt: u64,
    /// first byte never sent
    snd_max: u64,
    pub cwnd: u64,
    ssthresh: u64,
    /// the most in flight of late, and what `snd_una` has to reach for that to be long ago
    peak: (u64, u64),
    dupacks: u32,
    /// `SafeACK` of RFC 9937: the last ACK acknowledged new data and showed no loss
    safe_ack: bool,
    state: State,
    /// everything sent when the last loss was found. until `snd_una` reaches it there is no
    /// second reduction
    recover: u64,
    /// picoseconds, once there is a sample
    srtt_rttvar: Option<(u64, u64)>,
    rto: Duration,
    /// when the RTO expires, if anything is unacknowledged
    rto_at: Option<Time>,
    /// a timer is pending for this time
    timer: Option<Time>,
    /// with SACK
    rack: Option<Box<Rack>>,
    pacing_rate: Option<Rate>,
    /// when the next segment may leave by the pace, and whether a timer is pending for it
    paced_until: Time,
    waits: bool,
    pub dctcp: Alpha,
    pub retransmits: u32,
    pub timeouts: u32,
}

/// of a connection between two flows
#[derive(Clone)]
pub(super) struct Kept<C> {
    pub dst: HostId,
    since: Time,
    congestion: C,
    cwnd: u64,
    ssthresh: u64,
    srtt_rttvar: Option<(u64, u64)>,
    rto: Duration,
    alpha: u64,
}

/// RFC 8985
#[derive(Clone)]
struct Rack {
    board: Board,
    /// when the next segment is due to be taken for lost
    reorder_at: Option<Time>,
    /// when a tail loss probe is due
    probe_at: Option<Time>,
    /// the probe not yet acknowledged: `snd_max` once it had left, and when it left if it
    /// repeated a segment
    probe: Option<(u64, Option<Time>)>,
}

/// DCTCP's estimate of the fraction of bytes marked
#[derive(Clone, Default)]
pub(super) struct Alpha {
    /// in parts of `ONE`
    pub value: u64,
    /// bytes acknowledged, and those of them with ECE, since alpha last changed
    seen: (u64, u64),
    /// NewReno: bytes counted when a duplicate ACK said that they arrived, not acknowledged yet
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
    /// fast recovery of NewReno. `partial`: a partial ACK has come
    NewReno {
        partial: bool,
    },
    /// fast recovery with RACK. the window is for an algorithm that sets none itself
    Fast(Prr),
    /// RACK, after an RTO
    Loss,
}

/// RFC 9937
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

impl<C: CongestionControl> Sender<C> {
    pub fn new(
        config: &Config,
        congestion: C,
        (flow, dst): (Flow, Address),
        began: Time,
    ) -> Sender<C> {
        let mss = u64::from(config.mss);
        let window = Window {
            cwnd: u64::from(config.initial_window) * mss,
            ssthresh: u64::MAX,
        };
        let mut sender = Sender {
            flow,
            dst,
            began,
            congestion,
            snd_una: 0,
            snd_nxt: 0,
            snd_max: 0,
            cwnd: window.cwnd,
            ssthresh: window.ssthresh,
            peak: (0, 0),
            dupacks: 0,
            safe_ack: false,
            state: State::Open,
            recover: 0,
            srtt_rttvar: None,
            rto: config.min_rto,
            rto_at: None,
            timer: None,
            rack: (config.recovery != Recovery::NewReno).then(|| {
                Box::new(Rack {
                    board: Board::new(mss, flow.size, began),
                    reorder_at: None,
                    probe_at: None,
                    probe: None,
                })
            }),
            pacing_rate: None,
            paced_until: began,
            waits: false,
            dctcp: Alpha {
                value: config.dctcp.map_or(0, |dctcp| {
                    u64::from(dctcp.initial_alpha.min(1_024)) * ONE / 1_024
                }),
                ..Alpha::default()
            },
            retransmits: 0,
            timeouts: 0,
        };
        sender.pacing_rate = sender.congestion.start(began, flow.id, &window);
        assert!(
            sender.pacing_rate.is_none() || config.recovery == Recovery::Rack,
            "a congestion control that sets the pacing rate needs Recovery::Rack"
        );
        sender
    }

    /// what the next flow to the same host begins with
    pub fn keep(self, now: Time) -> Kept<C> {
        Kept {
            dst: self.flow.dst,
            since: now,
            congestion: self.congestion,
            cwnd: self.cwnd,
            ssthresh: self.ssthresh,
            srtt_rttvar: self.srtt_rttvar,
            rto: self.rto,
            alpha: self.dctcp.value,
        }
    }

    pub fn go_on(&mut self, config: &Config, kept: Kept<C>) {
        if self.pacing_rate.is_some() {
            return;
        }
        let rested = self.began - kept.since > kept.rto;
        let first = u64::from(config.initial_window) * u64::from(config.mss);
        self.cwnd = if rested {
            kept.cwnd.min(first)
        } else {
            kept.cwnd
        };
        (self.congestion, self.ssthresh) = (kept.congestion, kept.ssthresh);
        (self.srtt_rttvar, self.rto) = (kept.srtt_rttvar, kept.rto);
        self.dctcp.value = kept.alpha;
    }

    /// in fast recovery
    pub fn recovers(&self) -> bool {
        matches!(self.state, State::NewReno { .. } | State::Fast(_))
    }

    /// a loss is not repaired yet
    fn repairs(&self) -> bool {
        self.recovers() || matches!(self.state, State::Loss)
    }

    fn window(&self) -> Window {
        Window {
            cwnd: self.cwnd,
            ssthresh: self.ssthresh,
        }
    }

    /// bytes in flight: with NewReno all that is unacknowledged
    fn flight(&self) -> u64 {
        match &self.rack {
            Some(rack) => rack.board.in_flight(),
            None => self.snd_max - self.snd_una,
        }
    }

    fn srtt(&self) -> Duration {
        Duration::from_ps(self.srtt_rttvar.map_or(0, |(srtt, _)| srtt))
    }

    fn packet(&self, config: &Config, seq: u64, nic: &impl Nic<Tcp<C>>) -> Packet<Segment> {
        let len = u64::from(config.mss).min(self.flow.size - seq) as u32;
        Packet {
            dst: self.dst,
            src: nic.address(0),
            bytes: len + config.header,
            entropy: self.flow.id,
            rank: match &self.rack {
                Some(rack) if config.srpt => {
                    let left = self.flow.size - rack.board.delivered();
                    u32::try_from(left).unwrap_or(u32::MAX)
                }
                _ => 0,
            },
            class: config.class,
            ecn: match config.dctcp {
                Some(_) => Ecn::Ect,
                None => Ecn::NotEct,
            },
            trim: Trim::Never,
            header: Segment::Data {
                flow: self.flow.id,
                seq,
                len,
                ts: nic.now(),
                fin: seq + u64::from(len) == self.flow.size,
            },
        }
    }

    /// sends what cwnd and the pace allow. `acked`: an ACK has come
    pub fn fill(&mut self, config: &Config, acked: bool, nic: &mut impl Nic<Tcp<C>>) {
        let most = config.max_burst.unwrap_or(u32::MAX);
        let mut burst = most;
        while burst > 0
            && let Some(seq) = self.next()
        {
            let len = u64::from(config.mss).min(self.flow.size - seq);
            let window = self.cwnd.min(config.room());
            let room = match &self.rack {
                Some(rack) => window.saturating_sub(rack.board.in_flight()),
                None => (self.snd_una + window).saturating_sub(self.snd_nxt),
            };
            if len > room || !self.on_pace(nic) {
                break;
            }
            self.send(seq, config, nic);
            burst -= 1;
        }
        let flight = self.flight();
        if flight > self.peak.0 || self.snd_una >= self.peak.1 {
            self.peak = (flight, self.snd_max);
        }
        if acked || burst < most {
            self.schedule_probe(config, nic.now());
        }
        self.arm(nic);
    }

    /// first byte of the segment to send next, if there is one
    fn next(&mut self) -> Option<u64> {
        match &mut self.rack {
            Some(rack) => rack.board.next(),
            None => (self.snd_nxt < self.flow.size).then_some(self.snd_nxt),
        }
    }

    /// whether a segment may leave by the pace. if not, a timer is pending for when it may
    fn on_pace(&mut self, nic: &mut impl Nic<Tcp<C>>) -> bool {
        let wait = self.paced_until > nic.now();
        if wait && !self.waits {
            self.waits = true;
            let flow = self.flow.id;
            nic.timer(self.paced_until - nic.now(), Timer::Pace { flow });
        }
        !wait
    }

    fn send(&mut self, seq: u64, config: &Config, nic: &mut impl Nic<Tcp<C>>) {
        let end = (seq + u64::from(config.mss)).min(self.flow.size);
        let again = match &mut self.rack {
            Some(rack) => rack.board.leaves(seq, nic.now()),
            None => seq < self.snd_max,
        };
        self.retransmits += u32::from(again);
        nic.send(0, self.packet(config, seq, nic));
        if let State::Prr(prr) | State::Fast(prr) = &mut self.state {
            prr.prr_out += end - seq;
        }
        if let Some(pace) = self.pacing_rate {
            self.paced_until = self.paced_until.max(nic.now()) + pace.time(end - seq);
        }
        (self.snd_nxt, self.snd_max) = (end, self.snd_max.max(end));
    }

    fn retransmit(&mut self, config: &Config, nic: &mut impl Nic<Tcp<C>>) {
        self.retransmits += 1;
        nic.send(0, self.packet(config, self.snd_una, nic));
    }

    /// keeps a timer pending for the first of what is due while anything is unacknowledged
    fn arm(&mut self, nic: &mut impl Nic<Tcp<C>>) {
        if self.snd_una == self.snd_max {
            self.rto_at = None;
        } else if self.rto_at.is_none() {
            self.rto_at = Some(nic.now() + self.rto);
        }
        let Some(mut deadline) = self.rto_at else {
            return;
        };
        if let Some(rack) = &self.rack {
            let due = [rack.reorder_at, rack.probe_at].into_iter().flatten();
            deadline = due.fold(deadline, Time::min);
        }
        if self.timer.is_none_or(|timer| timer > deadline) {
            self.timer = Some(deadline);
            let flow = self.flow.id;
            nic.timer(deadline - nic.now(), Timer::Rto { flow });
        }
    }

    /// RFC 8985, 7.2: after two RTTs without an ACK a probe will find a loss at the tail
    /// that the RTO would have to
    fn schedule_probe(&mut self, config: &Config, now: Time) {
        let srtt = self.srtt();
        let quiet = matches!(self.state, State::Open | State::Cwr | State::Prr(_));
        let Some(rack) = &mut self.rack else {
            return;
        };
        let in_flight = rack.board.in_flight();
        rack.probe_at = None;
        if quiet
            && config.recovery == Recovery::Rack
            && in_flight > 0
            && srtt > Duration::ZERO
            && rack.probe.is_none()
            && !rack.board.has_gap()
        {
            let alone = in_flight <= u64::from(config.mss);
            let ack_delay = config.delayed_ack.filter(|_| alone);
            let at = now + srtt * 2 + ack_delay.unwrap_or(Duration::ZERO);
            rack.probe_at = Some(at).filter(|at| self.rto_at.is_none_or(|rto_at| *at < rto_at));
        }
    }

    /// RFC 8985, 7.3: new data if there is any, else the last segment again
    fn probe(&mut self, config: &Config, nic: &mut impl Nic<Tcp<C>>) {
        let Some(rack) = &self.rack else {
            return;
        };
        let new = self.snd_max < self.flow.size;
        let seq = if new { self.snd_max } else { rack.board.last() };
        self.send(seq, config, nic);
        self.rto_at = Some(nic.now() + self.rto);
        if let Some(rack) = &mut self.rack {
            rack.probe_at = None;
            rack.probe = Some((self.snd_max, (!new).then_some(nic.now())));
        }
    }

    /// RFC 6298, in picoseconds
    fn rtt_sample(&mut self, rtt: u64, config: &Config) {
        let (srtt, rttvar) = match self.srtt_rttvar {
            None => (rtt, rtt / 2),
            Some((srtt, rttvar)) => ((srtt * 7 + rtt) / 8, (rttvar * 3 + srtt.abs_diff(rtt)) / 4),
        };
        self.srtt_rttvar = Some((srtt, rttvar));
        let rto = Duration::from_ps(srtt + rttvar * 4);
        self.rto = rto.max(config.min_rto).min(config.max_rto);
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
        if ece && self.snd_una > alpha.cwr_end && !self.repairs() {
            self.dctcp.cwr_end = self.snd_max;
            let reduced = self.cwnd - (self.cwnd * self.dctcp.value / ONE) / 2;
            let mss = u64::from(config.mss);
            self.reduced(Cause::Ecn, mss);
            let min_cwnd = u64::from(dctcp.min_cwnd.max(1)) * mss;
            if dctcp.reduction == Reduction::Prr {
                self.ssthresh = reduced.max(min_cwnd);
                self.state = State::Prr(Prr::new(self.ssthresh, self.cwnd));
                self.prr(acked, mss);
            } else {
                self.cwnd = reduced.max(min_cwnd);
                self.ssthresh = self.cwnd;
                if dctcp.reduction == Reduction::Cwr {
                    self.state = State::Cwr;
                }
            }
            self.record(Cause::Ecn, self.ssthresh, nic);
        }
    }

    /// RFC 9937 on an ACK of `acked` bytes during a reduction. Linux's
    /// tcp_cwnd_reduction, in bytes
    fn prr(&mut self, acked: u64, mss: u64) {
        let flight = self.flight();
        let (State::Prr(prr) | State::Fast(prr)) = &mut self.state else {
            return;
        };
        prr.prr_delivered += acked;
        let may = if flight > prr.ssthresh {
            let share = (prr.prr_delivered * prr.ssthresh).div_ceil(prr.prior_cwnd);
            share.saturating_sub(prr.prr_out)
        } else {
            let behind = prr.prr_delivered.saturating_sub(prr.prr_out).max(acked);
            let more = if self.safe_ack { mss } else { 0 };
            (behind + more).min(prr.ssthresh - flight)
        };
        // the first ACK always lets a segment out
        let may = if prr.prr_out == 0 { may.max(mss) } else { may };
        self.cwnd = flight + may;
    }

    /// ssthresh from the congestion control, for congestion found by `cause`
    fn reduced(&mut self, cause: Cause, mss: u64) -> u64 {
        let mut flight = self.snd_max - self.snd_una;
        // with SACK that also counts what has arrived after a gap
        if self.rack.is_some() {
            flight = flight.min(self.cwnd);
        }
        self.congestion.reduce(cause, &self.window(), flight, mss)
    }

    fn record(&self, cause: Cause, cwnd: u64, nic: &mut impl Nic<Tcp<C>>) {
        let flow = self.flow.id;
        nic.record(|| Record::CwndReduced { flow, cause, cwnd });
    }

    /// cwnd on an ACK with no loss to repair
    fn grow(
        &mut self,
        config: &Config,
        acked: u64,
        (ts_echo, ece): (Time, bool),
        nic: &impl Nic<Tcp<C>>,
    ) {
        let now = nic.now();
        let mss = u64::from(config.mss);
        // everything sent before the reduction for ECN is acknowledged
        let cwr_done = self.snd_una > self.dctcp.cwr_end;
        if let (State::Prr(prr), true) = (&self.state, cwr_done) {
            self.cwnd = prr.ssthresh;
        }
        if cwr_done && !matches!(self.state, State::Loss) {
            self.state = State::Open;
        }
        self.prr(acked, mss);
        // Linux starts the next reduction before it would grow cwnd
        let uses_prr = |dctcp: Dctcp| dctcp.reduction == Reduction::Prr;
        let reduce_again = ece && cwr_done && config.dctcp.is_some_and(uses_prr);
        // a window that is not half used says nothing about the path (RFC 7661)
        let used = self.peak.0 * 2 >= self.cwnd;
        if used && matches!(self.state, State::Open | State::Loss) && !reduce_again {
            let mut window = self.window();
            let ack = Ack {
                now,
                mss,
                acked,
                srtt: self.srtt(),
                rtt: now - ts_echo,
                ece,
                signal: nic.signal(),
            };
            self.congestion.on_ack(&mut window, &ack);
            (self.cwnd, self.ssthresh) = (window.cwnd, window.ssthresh);
        }
    }

    /// returns whether the flow is done
    pub fn on_ack(&mut self, config: &Config, header: Segment, nic: &mut impl Nic<Tcp<C>>) -> bool {
        let Segment::Ack {
            ack,
            sack,
            ts_echo,
            ece,
            ..
        } = header
        else {
            return false;
        };
        if self.rack.is_some() {
            let first = ack + u64::from(sack.0);
            self.with_rack(
                config,
                (ack, first..first + u64::from(sack.1)),
                (ts_echo, ece),
                nic,
            );
        } else {
            self.with_newreno(config, ack, (ts_echo, ece), nic);
        }
        if let (Some(pacing), Some((srtt, _))) = (config.pacing, self.srtt_rttvar) {
            let slow = self.cwnd < self.ssthresh;
            let percent = if slow {
                pacing.slow_start
            } else {
                pacing.avoidance
            };
            let window = self.cwnd.min(config.room());
            self.pacing_rate = Some(Rate::per(
                window * u64::from(percent) / 100,
                Duration::from_ps(srtt),
            ));
        }
        self.fill(config, true, nic);
        self.snd_una == self.flow.size
    }

    /// RFC 6582
    fn with_newreno(
        &mut self,
        config: &Config,
        ack: u64,
        (ts_echo, ece): (Time, bool),
        nic: &mut impl Nic<Tcp<C>>,
    ) {
        let mss = u64::from(config.mss);
        self.safe_ack = ack > self.snd_una;
        if ack > self.snd_una {
            let acked = ack - self.snd_una;
            (self.snd_una, self.snd_nxt) = (ack, self.snd_nxt.max(ack));
            // the RTO starts again, but in a recovery with the first partial ACK alone
            if !matches!(self.state, State::NewReno { partial: true }) || ack >= self.recover {
                self.rto_at = None;
            }
            self.rtt_sample((nic.now() - ts_echo).as_ps(), config);
            if !self.recovers() {
                self.dupacks = 0;
                self.grow(config, acked, (ts_echo, ece), nic);
            } else if ack >= self.recover {
                // full ACK: recovery ends
                self.cwnd = self.ssthresh.min(self.flight().max(mss) + mss);
                (self.state, self.dupacks) = (State::Open, 0);
            } else {
                // partial ACK: one more segment was lost
                self.cwnd = self.cwnd.saturating_sub(acked) + mss;
                self.state = State::NewReno { partial: true };
                self.retransmit(config, nic);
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
            if self.recovers() {
                self.cwnd += mss;
            } else if self.dupacks == 3 && self.snd_una >= self.recover {
                self.ssthresh = self.reduced(Cause::DupAcks, mss);
                self.cwnd = self.ssthresh + 3 * mss;
                (self.state, self.recover) = (State::NewReno { partial: false }, self.snd_max);
                self.record(Cause::DupAcks, self.ssthresh, nic);
                self.retransmit(config, nic);
            } else if config.limited_transmit
                && self.dupacks < 3
                && let Some(seq) = self.next()
            {
                self.send(seq, config, nic);
            }
        }
    }

    /// RFC 8985, with the reduction of RFC 9937
    fn with_rack(
        &mut self,
        config: &Config,
        (ack, sack): (u64, Range<u64>),
        (ts_echo, ece): (Time, bool),
        nic: &mut impl Nic<Tcp<C>>,
    ) {
        let (now, mss) = (nic.now(), u64::from(config.mss));
        let Some(rack) = &mut self.rack else {
            return;
        };
        let prior_in_flight = rack.board.in_flight();
        let News {
            delivered: acked,
            sample,
        } = rack.board.acknowledge(now, ack, sack, ts_echo);
        // a probe that repeated a segment repaired a loss if the ACK is for it, and not for
        // the time before
        let ended = rack.probe.take_if(|(end, _)| ack >= *end);
        let repaired = ended.is_some_and(|(_, again)| again.is_some_and(|at| ts_echo >= at));
        let advanced = ack > self.snd_una;
        if advanced {
            self.snd_una = ack;
            self.rto_at = None;
        }
        if acked > 0 {
            self.rtt_sample((now - ts_echo).as_ps(), config);
        }
        let was_fast = matches!(self.state, State::Fast(_));
        if self.repairs() && self.snd_una >= self.recover {
            self.state = State::Open;
        }
        let lost = match config.recovery {
            Recovery::Rack => self.find_lost(mss, nic),
            _ => 0,
        };
        self.safe_ack = advanced && lost == 0;
        let delivery = Delivery {
            now,
            mss,
            acked,
            lost,
            delivered: self.rack.as_ref().map_or(0, |rack| rack.board.delivered()),
            prior_in_flight,
            in_flight: self.flight(),
            rtt: now - ts_echo,
            cwnd_limited: self.peak.0 + mss > self.cwnd,
            sample,
            ca_state: match self.state {
                State::Fast(_) => CaState::Recovery,
                State::Loss => CaState::Loss,
                _ => CaState::Open,
            },
        };
        let window = self.window();
        if let Some(control) = self.congestion.on_delivery(&window, &delivery) {
            (self.cwnd, self.pacing_rate) = (control.cwnd, Some(control.pacing_rate));
            if let (true, Some(rack)) = (control.app_limited, &mut self.rack) {
                rack.board.mark_app_limited();
            }
            return;
        }
        if was_fast && !matches!(self.state, State::Fast(_)) {
            self.cwnd = self.ssthresh;
        }
        if repaired && matches!(self.state, State::Open) {
            self.ssthresh = self.reduced(Cause::Rack, mss);
            self.cwnd = self.cwnd.min(self.ssthresh);
            self.record(Cause::Rack, self.cwnd, nic);
        } else if acked > 0 {
            match self.state {
                State::Fast(_) => self.prr(acked, mss),
                _ => self.grow(config, acked, (ts_echo, ece), nic),
            }
        }
        if let Some(dctcp) = config.dctcp {
            self.ecn_echo(config, dctcp, acked, ece, nic);
        }
    }

    /// what RACK takes for lost now, in bytes. the first of it begins a fast recovery
    fn find_lost(&mut self, mss: u64, nic: &mut impl Nic<Tcp<C>>) -> u64 {
        let (repairs, srtt, before) = (self.repairs(), self.srtt(), self.window());
        let Some(rack) = &mut self.rack else {
            return 0;
        };
        let window = rack.board.reordering_window(repairs, srtt);
        let tell = |lost: &LostSegment| self.congestion.on_loss(&before, lost);
        let (lost, due) = rack.board.detect(nic.now(), window, tell);
        rack.reorder_at = due;
        if lost > 0 && !repairs {
            let prior_cwnd = self.cwnd;
            self.ssthresh = self.reduced(Cause::Rack, mss);
            self.state = State::Fast(Prr::new(self.ssthresh, prior_cwnd));
            self.recover = self.snd_max;
            self.record(Cause::Rack, self.ssthresh.min(prior_cwnd), nic);
        }
        lost
    }

    /// the pace lets the next segment leave
    pub fn on_pace_timer(&mut self, config: &Config, nic: &mut impl Nic<Tcp<C>>) {
        self.waits = false;
        self.fill(config, false, nic);
    }

    /// a timer fired. if the RTO has expired: back to `snd_una` with a cwnd of one
    /// segment, and twice the RTO
    pub fn on_timer(&mut self, config: &Config, nic: &mut impl Nic<Tcp<C>>) {
        let (now, mss) = (nic.now(), u64::from(config.mss));
        let due = |at: Option<Time>| at.is_some_and(|at| at <= now);
        self.safe_ack = false;
        if due(self.timer) {
            self.timer = None;
        }
        if due(self.rto_at) {
            self.timeouts += 1;
            self.ssthresh = self.reduced(Cause::Timeout, mss);
            (self.dupacks, self.recover) = (0, self.snd_max);
            let (srtt, before) = (self.srtt(), self.window());
            if let Some(rack) = &mut self.rack {
                let window = rack.board.reordering_window(true, srtt);
                // with nothing but the RTO to go by, all is lost
                let spares = config.recovery == Recovery::Rack;
                let tell = |lost: &LostSegment| self.congestion.on_loss(&before, lost);
                rack.board.expire(now, spares.then_some(window), tell);
                (rack.reorder_at, rack.probe) = (None, None);
                self.state = State::Loss;
            } else {
                self.snd_nxt = self.snd_una;
                self.state = State::Open;
            }
            self.cwnd = mss + self.rack.as_ref().map_or(0, |rack| rack.board.in_flight());
            self.rto = (self.rto * 2).min(config.max_rto);
            self.rto_at = None;
            self.record(Cause::Timeout, self.cwnd, nic);
        } else if let Some(rack) = &self.rack {
            let (reorder, probe) = (due(rack.reorder_at), due(rack.probe_at));
            if reorder && self.find_lost(mss, nic) > 0 {
                self.prr(mss, mss);
            } else if probe {
                self.probe(config, nic);
            }
        }
        self.fill(config, false, nic);
    }
}

impl Prr {
    fn new(ssthresh: u64, prior_cwnd: u64) -> Prr {
        Prr {
            ssthresh,
            prior_cwnd,
            prr_delivered: 0,
            prr_out: 0,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::HostId;
    use crate::model::tcp::Algorithm;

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
        sender.state = State::Prr(Prr::new(7 * SEGMENT, 9 * SEGMENT));
        sender.safe_ack = true;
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

    /// RFC 9937 by hand, nine segments to seven. the first acknowledgement lets one segment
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
    /// or by this acknowledgement if that is more, and one segment if the ACK shows no loss:
    /// never all at once
    #[test]
    fn a_window_below_its_target_catches_up_slowly() {
        // five of the nine are acknowledged at once and nothing was sent: four are left,
        // three short of seven
        let mut sender = nine_to_seven();
        sender.snd_una = 5 * SEGMENT;
        sender.prr(5 * SEGMENT, SEGMENT);
        assert_eq!(sender.cwnd, 7 * SEGMENT);
        // three unacknowledged, and as much was sent as acknowledged. one more is
        // acknowledged: one for it and one more may leave, not the four it is short, and
        // the one alone if more is lost
        for (safe_ack, segments) in [(true, 2), (false, 1)] {
            let mut sender = nine_to_seven();
            (sender.snd_una, sender.safe_ack) = (6 * SEGMENT, safe_ack);
            if let State::Prr(prr) = &mut sender.state {
                (prr.prr_delivered, prr.prr_out) = (2 * SEGMENT, 3 * SEGMENT);
            }
            sender.prr(SEGMENT, SEGMENT);
            assert_eq!(sender.cwnd, (3 + segments) * SEGMENT);
        }
    }
}
