//! the congestion control that the authors ran

use margay::kernel::{Duration, Time};
use margay::model::tcp::{Ack, Cause, CongestionControl, Window};

/// `TcpCubic` of ns-3.39. it counts whole segments, leaves slow start by HyStart, and has no
/// Reno-friendly region, which is what lets a window grow fast where RTTs are short
#[derive(Clone, Default)]
pub struct Ns3Cubic {
    /// in segments
    last_max: u64,
    origin: u64,
    /// in seconds
    k: f64,
    epoch: Option<Time>,
    counted: u64,
    min_rtt: Option<Duration>,
    /// HyStart: a round trip, in which as much is acknowledged as was in flight. when it
    /// began, and the byte it ends at
    round: Option<(Time, u64)>,
    acked: u64,
    last_ack: Option<Time>,
    /// the first eight RTTs of the round, and the least of them
    samples: (u32, Duration),
    found: bool,
}

/// by Newton's method. `cbrt` may round in another way on another machine
fn cube_root(x: f64) -> f64 {
    if x == 0.0 {
        return 0.0;
    }
    let mut root = x.max(1.0);
    loop {
        let next = root - (root - x / (root * root)) / 3.0;
        if next >= root {
            return root;
        }
        root = next;
    }
}

impl Ns3Cubic {
    fn hystart(&mut self, window: &mut Window, (now, rtt, min): (Time, Duration, Duration)) {
        let Some((began, _)) = self.round else {
            return;
        };
        if self
            .last_ack
            .is_some_and(|last| now - last <= Duration::from_ms(2))
        {
            self.last_ack = Some(now);
            self.found |= now - began > min;
        }
        let (count, least) = self.samples;
        if count < 8 {
            self.samples = (count + 1, if count == 0 { rtt } else { least.min(rtt) });
        } else {
            let above = min.clamp(Duration::from_ms(4), Duration::from_s(1));
            self.found |= least > min + above;
        }
        if self.found {
            window.ssthresh = window.cwnd;
        }
    }

    /// segments acknowledged for one more in the window of `cwnd`
    fn count(&mut self, cwnd: u64, now: Time) -> u64 {
        let epoch = *self.epoch.get_or_insert(now);
        if epoch == now {
            let below = self.last_max.saturating_sub(cwnd);
            self.k = cube_root(below as f64 / 0.4);
            self.origin = self.last_max.max(cwnd);
        }
        let t = (now - epoch + self.min_rtt.unwrap_or(Duration::ZERO)).as_ps() as f64 / 1e12;
        let away = (t - self.k).abs();
        let delta = (0.4 * (away * away * away)) as u64;
        let target = if t < self.k {
            self.origin - delta
        } else {
            self.origin + delta
        };
        let count = match target > cwnd {
            true => cwnd / (target - cwnd),
            false => 100 * cwnd,
        };
        let most = if self.last_max == 0 { 20 } else { u64::MAX };
        count.min(most).max(2)
    }
}

impl CongestionControl for Ns3Cubic {
    fn on_ack(&mut self, window: &mut Window, ack: &Ack) {
        let (now, mss) = (ack.now, ack.mss);
        if self.min_rtt.is_none() {
            window.cwnd += 9 * mss;
        }
        if self
            .epoch
            .is_none_or(|epoch| now - epoch >= Duration::from_ms(10))
        {
            // by timestamps in milliseconds, where 0 stands for 1 us
            let ms = |time: Time| time.as_ps() / 1_000_000_000;
            let sent = Time::ZERO + (now - Time::ZERO - ack.rtt);
            let rtt = match ms(now) - ms(sent) {
                0 => Duration::from_us(1),
                ms => Duration::from_ms(ms),
            };
            let min = self.min_rtt.map_or(rtt, |min| min.min(rtt));
            self.min_rtt = Some(min);
            if !self.found && window.cwnd <= window.ssthresh && window.cwnd >= 16 * mss {
                self.hystart(window, (now, rtt, min));
            }
        }
        self.acked += ack.acked;
        let segments = ack.acked.div_ceil(mss);
        if window.cwnd < window.ssthresh {
            if self.round.is_none_or(|(_, end)| self.acked > end) {
                let end = self.acked - ack.acked + window.cwnd;
                (self.round, self.last_ack) = (Some((now, end)), Some(now));
                self.samples = (0, Duration::ZERO);
            }
            window.cwnd += segments * mss;
            return;
        }
        self.counted += segments;
        let count = self.count(window.cwnd / mss, now);
        if self.counted >= count {
            window.cwnd += mss;
            self.counted -= count;
        }
    }

    fn reduce(&mut self, cause: Cause, window: &Window, _: u64, mss: u64) -> u64 {
        let cwnd = window.cwnd / mss;
        self.last_max = match cwnd < self.last_max {
            true => (cwnd as f64 * 1.7 / 2.0) as u64,
            false => cwnd,
        };
        self.epoch = None;
        if cause == Cause::Timeout {
            *self = Ns3Cubic {
                counted: self.counted,
                acked: self.acked,
                ..Ns3Cubic::default()
            };
        }
        ((cwnd as f64 * 0.7) as u64).max(2) * mss
    }
}
