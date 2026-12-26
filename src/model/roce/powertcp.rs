//! PowerTCP (Addanki et al., NSDI 2022): the window follows the power of the bottleneck,
//! its arrival rate times what it holds, so it reacts to a queue and to its growth. from
//! telemetry, or from the RTT alone (theta-PowerTCP)

use super::control::{Feedback, RateControl, window};
use crate::kernel::{Duration, Time};
use crate::model::Rate;
use crate::model::program::telemetry::Path;

#[derive(Clone, Copy, Debug)]
pub struct Config {
    pub line: Rate,
    pub least: Rate,
    pub base_rtt: Duration,
    pub signal: Signal,
    /// gamma: weight of a new rate
    pub gain: f64,
    /// beta over the base RTT
    pub additive: Rate,
    /// power is measured against this part of what the link can do
    pub utilization: f64,
    /// a rate of change below this counts as this
    pub least_current: f64,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Signal {
    Telemetry,
    Rtt,
}

#[derive(Clone, Debug)]
pub struct PowerTcp {
    config: Config,
    rate: Rate,
    /// the rate of the last update
    reference: Rate,
    /// normalized power, averaged over a base RTT
    power: f64,
    round: u64,
    last: Path,
    /// the RTT of the last ACK, and when it came
    rtt: (Duration, Time),
    /// least RTT seen, where the signal is the RTT
    base_rtt: Duration,
}

impl PowerTcp {
    pub fn new(config: Config) -> PowerTcp {
        PowerTcp {
            config,
            rate: config.line,
            reference: config.line,
            power: 1.0,
            round: 0,
            last: Path::default(),
            rtt: (config.base_rtt, Time::ZERO),
            base_rtt: config.base_rtt,
        }
    }

    /// normalized power of the link that has the most, and the time it was measured over
    fn measure(&self, ack: &Feedback<Path>) -> (f64, Duration) {
        let least = self.config.least_current;
        let base = self.base_rtt.as_ps() as f64;
        if self.config.signal == Signal::Rtt {
            let (before, at) = self.rtt;
            let time = ack.now - at;
            let change = ack.rtt.as_ps() as f64 - before.as_ps() as f64;
            let current = (change / time.as_ps() as f64 + 1.0).max(least);
            return (current * ack.rtt.as_ps() as f64 / base, time);
        }
        let mut most = (0.0, Duration::ZERO);
        // a first ACK has nothing to compare with: it takes what the port did since the run
        // began, as the authors' simulator does
        let before = self
            .last
            .stamps()
            .map(|stamp| (stamp.at, stamp.sent, stamp.queue));
        let before = before.chain(std::iter::repeat((Time::ZERO, 0, 0)));
        for (now, (at, sent, queue)) in ack.telemetry.stamps().zip(before) {
            let speed = Rate::of(now.speed()).0 as f64;
            let time = now.at - at;
            let arrived =
                (now.sent + u64::from(now.queue)) as f64 - (sent + u64::from(queue)) as f64;
            let current = (arrived * 8e12 / time.as_ps() as f64 / speed).max(least);
            let voltage = f64::from(now.queue) * 8.0 / (speed * base * 1e-12) + 1.0;
            if current * voltage > most.0 {
                most = (current * voltage, time);
            }
        }
        most
    }
}

impl RateControl for PowerTcp {
    type Telemetry = Path;

    fn on_ack(&mut self, ack: &Feedback<Path>) {
        let ends_round = ack.acknowledged > self.round;
        if ends_round {
            self.round = ack.next;
        }
        if self.config.signal == Signal::Rtt {
            self.base_rtt = self.base_rtt.min(ack.rtt);
        }
        let (power, time) = self.measure(ack);
        let rtt = self.base_rtt.as_ps() as f64;
        let share = (time.as_ps() as f64).min(rtt) / rtt;
        self.power = self.power * (1.0 - share) + power * share;
        let Config {
            gain,
            utilization,
            least,
            line,
            ..
        } = self.config;
        let toward = (self.reference.times(utilization / self.power)).plus(self.config.additive);
        let rate = toward.times(gain).plus(self.reference.times(1.0 - gain));
        self.rate = rate.clamp(least, line);
        if ends_round {
            self.reference = self.rate;
        }
        (self.last, self.rtt) = (*ack.telemetry, (ack.rtt, ack.now));
    }

    fn rate(&mut self, _: Time) -> Rate {
        self.rate
    }

    fn window(&self) -> Option<u64> {
        window(self.rate, Some(self.base_rtt))
    }
}
