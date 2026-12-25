//! simulated time. integer picoseconds: 2^64 ps is 213 days

use std::fmt;
use std::ops::{Add, Mul, Sub};

/// picoseconds since the run began
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Debug, Default)]
pub struct Time(u64);

/// span between two instants, in picoseconds
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Debug, Default)]
pub struct Duration(u64);

impl Time {
    /// start of every run
    pub const ZERO: Time = Time(0);
    /// last instant. as a limit: run until no event is left
    pub const MAX: Time = Time(u64::MAX);

    /// instant `ps` picoseconds after the start
    pub const fn from_ps(ps: u64) -> Time {
        Time(ps)
    }

    /// picoseconds since the start
    pub const fn as_ps(self) -> u64 {
        self.0
    }

    /// `None` past the last instant
    pub const fn checked_add(self, span: Duration) -> Option<Time> {
        match self.0.checked_add(span.0) {
            Some(ps) => Some(Time(ps)),
            None => None,
        }
    }
}

impl Duration {
    /// no time
    pub const ZERO: Duration = Duration(0);

    /// `ps` picoseconds
    pub const fn from_ps(ps: u64) -> Duration {
        Duration(ps)
    }

    /// `ns` nanoseconds
    pub const fn from_ns(ns: u64) -> Duration {
        Duration::scaled(ns, 1_000)
    }

    /// `us` microseconds
    pub const fn from_us(us: u64) -> Duration {
        Duration::scaled(us, 1_000_000)
    }

    /// `ms` milliseconds
    pub const fn from_ms(ms: u64) -> Duration {
        Duration::scaled(ms, 1_000_000_000)
    }

    /// `s` seconds
    pub const fn from_s(s: u64) -> Duration {
        Duration::scaled(s, 1_000_000_000_000)
    }

    /// length in picoseconds
    pub const fn as_ps(self) -> u64 {
        self.0
    }

    const fn scaled(count: u64, ps: u64) -> Duration {
        match count.checked_mul(ps) {
            Some(ps) => Duration(ps),
            None => panic!("duration past 2^64 ps"),
        }
    }
}

impl Add<Duration> for Time {
    type Output = Time;

    fn add(self, span: Duration) -> Time {
        self.checked_add(span).expect("time past 2^64 ps")
    }
}

impl Sub for Time {
    type Output = Duration;

    fn sub(self, earlier: Time) -> Duration {
        Duration(self.0.checked_sub(earlier.0).expect("later minus earlier"))
    }
}

impl Add for Duration {
    type Output = Duration;

    fn add(self, other: Duration) -> Duration {
        Duration(self.0.checked_add(other.0).expect("duration past 2^64 ps"))
    }
}

impl Sub for Duration {
    type Output = Duration;

    fn sub(self, shorter: Duration) -> Duration {
        Duration(self.0.checked_sub(shorter.0).expect("longer minus shorter"))
    }
}

impl Mul<u64> for Duration {
    type Output = Duration;

    fn mul(self, count: u64) -> Duration {
        Duration::scaled(count, self.0)
    }
}

impl fmt::Display for Time {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        write!(f, "{} ps", self.0)
    }
}

impl fmt::Display for Duration {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        write!(f, "{} ps", self.0)
    }
}
