//! a connection that moves to another path by itself: it takes another entropy value, and
//! switches that hash it for ECMP send its segments another way

use super::Config;
use crate::kernel::{Duration, Time};

/// when many segments come marked: FlowBender (Kabbani et al., CoNEXT 2014) and PLB (Qureshi
/// et al., SIGCOMM 2022). an RTT with `threshold` of its segments marked, in parts per
/// million, or more is congested
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Repathing {
    pub threshold: u32,
    /// congested RTTs in a row, after which a connection moves
    pub rounds: u32,
    /// the same for one with nothing in flight, as before each flow of
    /// `Config::persistent_connections`
    pub idle_rounds: u32,
    /// it stays this long after an RTO, which may have moved it away from a failure
    pub pause: Duration,
}

/// of the segments of a connection
#[derive(Clone, Copy)]
pub(super) struct Entropy {
    pub value: u32,
    /// congested RTTs in a row
    congested: u32,
    stays_until: Time,
}

impl Entropy {
    pub fn new(value: u32) -> Entropy {
        Entropy {
            value,
            congested: 0,
            stays_until: Time::ZERO,
        }
    }

    /// an RTT has ended, in which this share of the segments came marked
    pub fn round(&mut self, config: &Config, (marked, of): (u64, u64), now: Time) {
        let Some(Repathing {
            threshold, rounds, ..
        }) = config.repathing
        else {
            return;
        };
        let congested = u128::from(marked) * 1_000_000 >= u128::from(of) * u128::from(threshold);
        self.congested = if congested { self.congested + 1 } else { 0 };
        self.move_after(rounds, now);
    }

    /// nothing is in flight, and a flow begins
    pub fn idle(&mut self, config: &Config, now: Time) {
        if let Some(repathing) = config.repathing {
            self.move_after(repathing.idle_rounds, now);
        }
    }

    pub fn timeout(&mut self, config: &Config, now: Time) {
        if config.protective_reroute {
            self.change();
        }
        self.congested = 0;
        if let Some(repathing) = config.repathing {
            self.stays_until = now + repathing.pause;
        }
    }

    fn move_after(&mut self, rounds: u32, now: Time) {
        if self.congested >= rounds && now >= self.stays_until {
            self.change();
        }
    }

    fn change(&mut self) {
        (self.value, self.congested) = (self.value.wrapping_add(1), 0);
    }
}

/// of the ACKs for a flow
#[derive(Clone, Copy)]
pub(super) struct AckEntropy {
    pub value: u32,
    duplicates: u32,
}

impl AckEntropy {
    pub fn new(value: u32) -> AckEntropy {
        AckEntropy {
            value,
            duplicates: 0,
        }
    }

    /// a segment has come that had come before. one may be a tail loss probe, and from the
    /// second on they say that ACKs do not get through
    pub fn duplicate(&mut self, config: &Config) {
        self.duplicates += 1;
        if config.protective_reroute && self.duplicates > 1 {
            self.value = self.value.wrapping_add(1);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::presets::linux_6_18;

    #[test]
    fn plb_moves_after_congested_rounds_in_a_row() {
        let config = Config {
            repathing: Some(linux_6_18::PLB),
            ..linux_6_18::TCP_DCTCP
        };
        let second = |second| Time::ZERO + Duration::from_s(second);
        let mut entropy = Entropy::new(7);
        let rounds = |entropy: &mut Entropy, marked, count, now| {
            for _ in 0..count {
                entropy.round(&config, (marked, 10), second(now));
            }
            entropy.value
        };
        assert_eq!(rounds(&mut entropy, 5, 11, 0), 7);
        assert_eq!(rounds(&mut entropy, 4, 1, 0), 7);
        assert_eq!(rounds(&mut entropy, 5, 11, 0), 7);
        assert_eq!(rounds(&mut entropy, 5, 1, 0), 8);
        // three are enough before a flow
        assert_eq!(rounds(&mut entropy, 10, 2, 0), 8);
        entropy.idle(&config, second(0));
        assert_eq!(rounds(&mut entropy, 10, 1, 0), 8);
        entropy.idle(&config, second(0));
        assert_eq!(entropy.value, 9);
        // away from a failure, and there it stays for a minute
        entropy.timeout(&config, second(1));
        assert_eq!(rounds(&mut entropy, 10, 20, 60), 10);
        assert_eq!(rounds(&mut entropy, 10, 1, 61), 11);
    }
}
