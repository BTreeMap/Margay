//! BBR version 1 (Cardwell et al., ACM Queue 2016), as draft-cardwell-iccrg-bbr-congestion-
//! control-00 has it: it paces at the highest rate the path has delivered of late, with a
//! window of about two BDPs. needs `Recovery::Rack`.
//! simplified: no estimate for policers, and no allowance for ACKs that come in bunches

use super::Cause;
use super::congestion::{Ack, CongestionControl, Control, Delivery, Repair, Window};
use crate::kernel::{Duration, Time};
use crate::model::{Random, Rate};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Config {
    /// of the pace and of cwnd in Startup, in thousandths: 2 / ln 2, which doubles the rate
    /// every RTT
    pub high_gain: u32,
    /// of the pace over the estimate, in thousandths
    pub margin: u32,
    /// the bandwidth is the highest of this many round trips
    pub bw_rounds: u64,
    /// the RTT is the lowest of this long
    pub min_rtt_window: Duration,
    /// how long ProbeRTT keeps four segments in flight
    pub probe_rtt: Duration,
    /// segments that cwnd leaves for what waits inside the hosts
    pub quanta: u64,
    /// of the phase in which ProbeBW begins
    pub seed: u64,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Mode {
    Startup,
    Drain,
    ProbeBw,
    ProbeRtt,
}

/// of the pace in the eight phases of ProbeBW, in thousandths
const CYCLE: [u32; 8] = [1_250, 750, 1_000, 1_000, 1_000, 1_000, 1_000, 1_000];
/// of cwnd in ProbeBW
const CWND_GAIN: u32 = 2_000;
const UNIT: u32 = 1_000;
const MIN_SEGMENTS: u64 = 4;
/// what the first RTT is taken for
const NOMINAL_RTT: Duration = Duration::from_ms(1);

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Bbr {
    config: Config,
    random: u64,
    mode: Mode,
    /// the best samples, each later and lower than the one before, by the round they came in
    best: [(u64, Rate); 3],
    min_rtt: Duration,
    min_rtt_at: Time,
    seen_rtt: bool,
    round: u64,
    /// the round ends when a segment arrives that left with this much delivered
    round_ends: u64,
    /// the bandwidth when it last grew by a quarter, and rounds since then
    full: Rate,
    full_rounds: u32,
    /// the pipe has been full
    filled: bool,
    phase: usize,
    phase_at: Time,
    pace: Rate,
    repair: Repair,
    /// first round of a recovery: a segment out for a segment in
    conserving: bool,
    /// cwnd before the recovery or ProbeRTT
    prior_cwnd: u64,
    /// when ProbeRTT may end, and whether a round has passed in it
    probe_ends: Option<Time>,
    probe_round: bool,
}

impl Bbr {
    pub const fn new(config: Config) -> Bbr {
        Bbr {
            config,
            random: 0,
            mode: Mode::Startup,
            best: [(0, Rate(0)); 3],
            min_rtt: Duration::MAX,
            min_rtt_at: Time::ZERO,
            seen_rtt: false,
            round: 0,
            round_ends: 0,
            full: Rate(0),
            full_rounds: 0,
            filled: false,
            phase: 0,
            phase_at: Time::ZERO,
            pace: Rate(0),
            repair: Repair::None,
            conserving: false,
            prior_cwnd: 0,
            probe_ends: None,
            probe_round: false,
        }
    }

    pub fn mode(&self) -> Mode {
        self.mode
    }

    /// the estimate of the bandwidth
    pub fn bw(&self) -> Rate {
        self.best[0].1
    }

    pub fn min_rtt(&self) -> Duration {
        self.min_rtt
    }

    /// in thousandths: of the pace, and of cwnd
    fn gains(&self) -> (u32, u32) {
        let high = self.config.high_gain;
        match self.mode {
            Mode::Startup => (high, high),
            Mode::Drain => (UNIT * UNIT / high, high),
            Mode::ProbeBw => (CYCLE[self.phase], CWND_GAIN),
            Mode::ProbeRtt => (UNIT, UNIT),
        }
    }

    /// `gain` BDPs and room for what waits inside the hosts, in bytes
    fn inflight(&self, gain: u32, mss: u64) -> u64 {
        let probing = self.mode == Mode::ProbeBw && self.phase == 0;
        let more = self.config.quanta + if probing { 2 } else { 0 };
        self.bw().bytes(self.min_rtt) * u64::from(gain) / u64::from(UNIT) + more * mss
    }

    /// the highest of the last rounds, after Kathleen Nichols' filter in Linux: of three
    /// samples the best is kept, and the next in line once it is too old
    fn update_bw(&mut self, rate: Rate) {
        let (new, rounds) = ((self.round, rate), self.config.bw_rounds);
        let best = &mut self.best;
        if rate >= best[0].1 || self.round - best[2].0 > rounds {
            *best = [new; 3];
            return;
        }
        if rate >= best[1].1 {
            (best[1], best[2]) = (new, new);
        } else if rate >= best[2].1 {
            best[2] = new;
        }
        let age = self.round - best[0].0;
        if age > rounds {
            *best = [best[1], best[2], new];
            if self.round - best[0].0 > rounds {
                *best = [best[1], best[2], new];
            }
        } else if best[1].0 == best[0].0 && age > rounds / 4 {
            (best[1], best[2]) = (new, new);
        } else if best[2].0 == best[1].0 && age > rounds / 2 {
            best[2] = new;
        }
    }

    fn probe_bw(&mut self, now: Time) {
        // any phase but the one that drains
        let start = Random::new(self.random, 0, 0).below(7) as usize;
        self.random = self.random.wrapping_add(1);
        self.mode = Mode::ProbeBw;
        (self.phase, self.phase_at) = ((8 - start) % 8, now);
    }

    fn update_phase(&mut self, delivery: &Delivery) {
        if self.mode != Mode::ProbeBw {
            return;
        }
        let (gain, full) = (
            CYCLE[self.phase],
            delivery.now - self.phase_at > self.min_rtt,
        );
        let next = match gain {
            // until there is as much in flight as this pace is for
            1_250 => {
                let enough = delivery.prior_in_flight >= self.inflight(gain, delivery.mss);
                full && (delivery.lost > 0 || enough)
            }
            750 => full || delivery.prior_in_flight <= self.inflight(UNIT, delivery.mss),
            _ => full,
        };
        if next {
            (self.phase, self.phase_at) = ((self.phase + 1) % 8, delivery.now);
        }
    }

    /// whether three rounds have passed without a quarter more bandwidth
    fn update_filled(&mut self, round_began: bool, limited: bool) {
        if self.filled || !round_began || limited {
            return;
        }
        if self.bw().0 >= self.full.0 + self.full.0 / 4 {
            (self.full, self.full_rounds) = (self.bw(), 0);
        } else {
            self.full_rounds += 1;
            self.filled = self.full_rounds >= 3;
        }
    }

    /// true while samples say nothing of the path
    fn update_min_rtt(&mut self, delivery: &Delivery, round_began: bool, window: &Window) -> bool {
        let Delivery { now, mss, .. } = *delivery;
        let expired = now > self.min_rtt_at + self.config.min_rtt_window;
        if delivery.rtt <= self.min_rtt || expired {
            (self.min_rtt, self.min_rtt_at) = (delivery.rtt, now);
        }
        if expired && self.mode != Mode::ProbeRtt {
            self.save(window.cwnd);
            (self.mode, self.probe_ends) = (Mode::ProbeRtt, None);
        }
        if self.mode != Mode::ProbeRtt {
            return false;
        }
        match self.probe_ends {
            None if delivery.in_flight <= MIN_SEGMENTS * mss => {
                self.probe_ends = Some(now + self.config.probe_rtt);
                (self.probe_round, self.round_ends) = (false, delivery.delivered);
            }
            None => {}
            Some(ends) => {
                self.probe_round |= round_began;
                if self.probe_round && now > ends {
                    self.min_rtt_at = now;
                    if self.filled {
                        self.probe_bw(now);
                    } else {
                        self.mode = Mode::Startup;
                    }
                }
            }
        }
        true
    }

    fn save(&mut self, cwnd: u64) {
        let kept = self.repair != Repair::None || self.mode == Mode::ProbeRtt;
        self.prior_cwnd = if kept {
            self.prior_cwnd.max(cwnd)
        } else {
            cwnd
        };
    }

    fn update_pace(&mut self, delivery: &Delivery, cwnd: u64) {
        if !self.seen_rtt {
            self.seen_rtt = true;
            self.pace = self.paced(Rate::per(cwnd, delivery.rtt), self.config.high_gain);
        }
        let pace = self.paced(self.bw(), self.gains().0);
        if self.filled || pace > self.pace {
            self.pace = pace;
        }
    }

    fn paced(&self, rate: Rate, gain: u32) -> Rate {
        let unit = u128::from(UNIT);
        let pace = u128::from(rate.0) * u128::from(gain) * u128::from(self.config.margin);
        Rate((pace / (unit * unit)) as u64)
    }

    fn cwnd(&mut self, delivery: &Delivery, cwnd: u64) -> u64 {
        let Delivery {
            mss,
            acked,
            in_flight,
            ..
        } = *delivery;
        let mut cwnd = cwnd.saturating_sub(delivery.lost).max(mss);
        match (self.repair, delivery.repair) {
            (Repair::None | Repair::Timeout, Repair::Fast) => {
                (self.conserving, self.round_ends) = (true, delivery.delivered);
                cwnd = in_flight + acked;
            }
            (Repair::Fast | Repair::Timeout, Repair::None) => {
                self.conserving = false;
                cwnd = cwnd.max(self.prior_cwnd);
            }
            _ => {}
        }
        self.repair = delivery.repair;
        if self.conserving {
            return cwnd.max(in_flight + acked);
        }
        let target = self.inflight(self.gains().1, mss);
        if self.filled {
            cwnd = (cwnd + acked).min(target);
        } else if cwnd < target || delivery.delivered < 10 * mss {
            cwnd += acked;
        }
        cwnd.max(MIN_SEGMENTS * mss)
    }
}

impl CongestionControl for Bbr {
    fn start(&mut self, now: Time, flow: u32, window: &Window) -> Option<Rate> {
        self.random = Random::new(self.config.seed, flow, 0).next();
        self.min_rtt_at = now;
        self.pace = self.paced(Rate::per(window.cwnd, NOMINAL_RTT), self.config.high_gain);
        Some(self.pace)
    }

    fn on_delivery(&mut self, window: &Window, delivery: &Delivery) -> Option<Control> {
        let mut round_began = false;
        if let Some(sample) = delivery.sample {
            if sample.prior_delivered >= self.round_ends {
                self.round_ends = delivery.delivered;
                self.round += 1;
                (round_began, self.conserving) = (true, false);
            }
            if !sample.limited || sample.rate >= self.bw() {
                self.update_bw(sample.rate);
            }
        }
        self.update_phase(delivery);
        self.update_filled(
            round_began,
            delivery.sample.is_some_and(|sample| sample.limited),
        );
        if self.mode == Mode::Startup && self.filled {
            self.mode = Mode::Drain;
        }
        if self.mode == Mode::Drain && delivery.in_flight <= self.inflight(UNIT, delivery.mss) {
            self.probe_bw(delivery.now);
        }
        let was = self.mode;
        let limited = self.update_min_rtt(delivery, round_began, window);
        let mut cwnd = window.cwnd;
        if was == Mode::ProbeRtt && self.mode != Mode::ProbeRtt {
            cwnd = cwnd.max(self.prior_cwnd);
        }
        self.update_pace(delivery, window.cwnd);
        if delivery.acked > 0 {
            cwnd = self.cwnd(delivery, cwnd);
        }
        if self.mode == Mode::ProbeRtt {
            cwnd = cwnd.min(MIN_SEGMENTS * delivery.mss);
        }
        Some(Control {
            cwnd,
            pace: self.pace,
            limited,
        })
    }

    /// `on_delivery` does it all
    fn on_ack(&mut self, _: &mut Window, _: &Ack) {}

    fn reduce(&mut self, cause: Cause, window: &Window, _: u64, _: u64) -> u64 {
        self.save(window.cwnd);
        if cause == Cause::Timeout {
            (self.repair, self.full) = (Repair::Timeout, Rate(0));
        }
        window.ssthresh
    }
}
