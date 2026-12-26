//! congestion control that sets the rate of a flow, and its window if it has one

use crate::kernel::{Duration, Time};
use crate::model::port::Speed;
use crate::model::program::telemetry::Stamped;
use std::hash::Hash;

/// bits a second
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
pub struct Rate(pub u64);

impl Rate {
    pub const fn gbps(gbps: u64) -> Rate {
        Rate(gbps * 1_000_000_000)
    }

    pub const fn mbps(mbps: u64) -> Rate {
        Rate(mbps * 1_000_000)
    }

    /// of a link: whole bits a second
    pub const fn of(speed: Speed) -> Rate {
        Rate(8_000_000_000_000 / speed.byte().as_ps())
    }

    /// that `bytes` take
    pub fn time(self, bytes: u64) -> Duration {
        let ps = u128::from(bytes) * 8_000_000_000_000 / u128::from(self.0.max(1));
        Duration::from_ps(u64::try_from(ps).unwrap_or(u64::MAX / 2))
    }

    /// bytes in `time`
    pub fn bytes(self, time: Duration) -> u64 {
        (u128::from(self.0) * u128::from(time.as_ps()) / 8_000_000_000_000) as u64
    }

    pub(super) fn times(self, factor: f64) -> Rate {
        Rate((self.0 as f64 * factor) as u64)
    }

    pub(super) fn plus(self, more: Rate) -> Rate {
        Rate(self.0.saturating_add(more.0))
    }
}

/// what an ACK tells the sender
#[derive(Clone, Copy, Debug)]
pub struct Feedback<'a, T> {
    pub now: Time,
    /// bytes acknowledged so far, and the next byte the flow will send
    pub acknowledged: u64,
    pub next: u64,
    /// a packet it acknowledges was marked CE
    pub marked: bool,
    /// from when the data packet left to now
    pub rtt: Duration,
    /// what switches wrote into the data packet
    pub telemetry: &'a T,
}

/// of one flow. an algorithm with timers works out what they did when it is next asked
pub trait RateControl: Clone {
    /// what a data packet collects on its way and its ACK brings back
    type Telemetry: Clone + Hash + Default + Stamped;

    fn on_ack(&mut self, feedback: &Feedback<Self::Telemetry>);
    fn rate(&mut self, now: Time) -> Rate;
    /// most bytes in flight. none for an algorithm that sets a rate alone
    fn window(&self) -> Option<u64>;
}

/// one rate for ever
#[derive(Clone, Copy, Debug)]
pub struct Fixed(pub Rate);

impl RateControl for Fixed {
    type Telemetry = ();

    fn on_ack(&mut self, _: &Feedback<()>) {}

    fn rate(&mut self, _: Time) -> Rate {
        self.0
    }

    fn window(&self) -> Option<u64> {
        None
    }
}

/// the window of a rate-based algorithm that has one: what `rate` sends in a base RTT
/// (HPCC, section 3.2)
pub(super) fn window(rate: Rate, base_rtt: Option<Duration>) -> Option<u64> {
    base_rtt.map(|rtt| rate.bytes(rtt).max(1))
}
