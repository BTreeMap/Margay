//! TIMELY (Mittal et al., SIGCOMM 2015): the rate follows the gradient of the RTT, once a
//! round trip. algorithm 1 of the paper, with its hyperactive increase

use super::control::{Feedback, RateControl, window};
use crate::kernel::{Duration, Time};
use crate::model::Rate;

#[derive(Clone, Copy, Debug)]
pub struct Config {
    pub line: Rate,
    pub least: Rate,
    /// alpha: weight of a new RTT difference
    pub gain: f64,
    /// beta
    pub decrease: f64,
    /// below `low` the rate grows whatever the gradient, above `high` it falls
    pub low: Duration,
    pub high: Duration,
    /// D_minRTT: what a difference is measured against
    pub min_rtt: Duration,
    /// delta, and what takes its place after `hyperactive` increases in a row
    pub additive: Rate,
    pub hyper: Rate,
    pub hyperactive: u32,
    /// holds a flow to what its rate sends in this time. the paper has no window
    pub window: Option<Duration>,
}

#[derive(Clone, Debug)]
pub struct Timely {
    config: Config,
    rate: Rate,
    /// smoothed difference between RTTs, in picoseconds
    difference: f64,
    rtt: Duration,
    increases: u32,
    round: u64,
}

impl Timely {
    pub fn new(config: Config) -> Timely {
        Timely {
            config,
            rate: config.line,
            difference: 0.0,
            rtt: Duration::ZERO,
            increases: 0,
            round: 0,
        }
    }
}

impl RateControl for Timely {
    type Telemetry = ();

    fn on_ack(&mut self, ack: &Feedback<()>) {
        if ack.acknowledged <= self.round {
            return;
        }
        let first = self.round == 0;
        self.round = ack.next;
        let before = std::mem::replace(&mut self.rtt, ack.rtt);
        if first {
            return;
        }
        let Config {
            line,
            least,
            gain,
            decrease,
            low,
            high,
            min_rtt,
            additive,
            hyper,
            hyperactive,
            ..
        } = self.config;
        let ps = |time: Duration| time.as_ps() as f64;
        self.difference = (1.0 - gain) * self.difference + gain * (ps(ack.rtt) - ps(before));
        let gradient = self.difference / ps(min_rtt);
        let factor = if ack.rtt < low || (ack.rtt <= high && gradient <= 0.0) {
            None
        } else if ack.rtt > high {
            Some(1.0 - decrease * (1.0 - ps(high) / ps(ack.rtt)))
        } else {
            Some((1.0 - decrease * gradient).max(0.0))
        };
        match factor {
            Some(factor) => {
                self.rate = self.rate.times(factor).max(least);
                self.increases = 0;
            }
            None => {
                let step = if self.increases < hyperactive {
                    additive
                } else {
                    hyper
                };
                self.rate = self.rate.plus(step).min(line);
                self.increases += 1;
            }
        }
    }

    fn rate(&mut self, _: Time) -> Rate {
        self.rate
    }

    fn window(&self) -> Option<u64> {
        window(self.rate, self.config.window)
    }
}
