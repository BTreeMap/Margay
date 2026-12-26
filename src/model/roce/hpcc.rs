//! HPCC (Li et al., SIGCOMM 2019): each ACK tells how full every link of the path is, and
//! the sender steers the fullest to `utilization`. algorithm 1 of the paper, in the form of
//! one rate for the path

use super::control::{Feedback, RateControl, window};
use crate::kernel::{Duration, Time};
use crate::model::Rate;
use crate::model::program::telemetry::Path;

#[derive(Clone, Copy, Debug)]
pub struct Config {
    /// of the NIC: where a flow begins, and its greatest rate
    pub line: Rate,
    pub least: Rate,
    pub base_rtt: Duration,
    /// eta: 0.95 in the paper
    pub utilization: f64,
    /// maxStage: this many additive increases in a row, then a multiplicative one
    pub stages: u32,
    /// what each update adds, W_AI over the base RTT
    pub additive: Rate,
}

#[derive(Clone, Debug)]
pub struct Hpcc {
    config: Config,
    rate: Rate,
    /// W^c over the base RTT: the rate of the last update, from which every ACK of the round
    /// trip that follows is worked out
    reference: Rate,
    /// U: utilization of the fullest link, averaged over a base RTT
    utilization: f64,
    stage: u32,
    /// the round trip ends with the ACK of this byte
    round: u64,
    last: Path,
}

impl Hpcc {
    pub fn new(config: Config) -> Hpcc {
        Hpcc {
            config,
            rate: config.line,
            reference: config.line,
            utilization: 1.0,
            stage: 0,
            round: 0,
            last: Path::default(),
        }
    }

    /// the most any link of the path sent and held since the last ACK, as a part of what it
    /// sends in a base RTT, and the time between the two
    fn measure(&self, path: &Path) -> (f64, Duration) {
        let Config { line, base_rtt, .. } = self.config;
        let held_at_line = line.bytes(base_rtt) as f64;
        let mut most = (0.0, Duration::ZERO);
        for (now, before) in path.stamps().zip(self.last.stamps()) {
            let speed = Rate::of(now.speed()).0 as f64;
            let time = now.at - before.at;
            let sent = (now.sent - before.sent) as f64 * 8e12 / time.as_ps() as f64;
            let queue = f64::from(now.queue.min(before.queue)) * line.0 as f64 / speed;
            let used = sent / speed + queue / held_at_line;
            if used > most.0 {
                most = (used, time);
            }
        }
        most
    }
}

impl RateControl for Hpcc {
    type Telemetry = Path;

    fn on_ack(&mut self, ack: &Feedback<Path>) {
        let first = self.round == 0;
        let ends_round = ack.acknowledged > self.round;
        if !first {
            let (used, time) = self.measure(ack.telemetry);
            let rtt = self.config.base_rtt.as_ps() as f64;
            let share = (time.as_ps() as f64).min(rtt) / rtt;
            self.utilization = self.utilization * (1.0 - share) + used * share;
            let over = self.utilization / self.config.utilization;
            let multiply = over >= 1.0 || self.stage >= self.config.stages;
            let rate = match multiply {
                true => self.reference.times(1.0 / over),
                false => self.reference,
            };
            let Config { least, line, .. } = self.config;
            self.rate = rate.plus(self.config.additive).clamp(least, line);
            if ends_round {
                self.reference = self.rate;
                self.stage = if multiply { 0 } else { self.stage + 1 };
            }
        }
        self.last = *ack.telemetry;
        if ends_round {
            self.round = ack.next;
        }
    }

    fn rate(&mut self, _: Time) -> Rate {
        self.rate
    }

    fn window(&self) -> Option<u64> {
        window(self.rate, Some(self.config.base_rtt))
    }
}
