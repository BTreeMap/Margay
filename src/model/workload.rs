//! flows as measured networks carry them: sizes from a published distribution, starts
//! as a Poisson process at every host. integers only, so that a workload is the same
//! on every machine. sources of the distributions: docs/workloads.md

use super::random::Random;
use crate::kernel::{Duration, Time};

/// one in a cumulative distribution
const WHOLE: u32 = 10_000;
/// no flow is larger: 2^50 bytes
const LARGEST: u64 = 1 << 50;

/// sizes of flows as a cumulative distribution: of every 10,000 flows, `.1` have `.0` bytes
/// or fewer. between two points sizes are spread evenly
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Sizes<'a>(&'a [(u64, u32)]);

/// why points are no distribution
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum SizesError {
    /// the first point is not at 0 of 10,000, or the last not at 10,000
    Ends,
    /// a point is not above the one before it, in bytes and in flows
    Order,
    /// a size is above 2^50 bytes
    Large,
}

/// web search, as the DCTCP paper measured it and pFabric, HPCC and others simulate it
pub const WEB_SEARCH: Sizes<'static> = Sizes(&[
    (0, 0),
    (10_000, 1_500),
    (20_000, 2_000),
    (30_000, 3_000),
    (50_000, 4_000),
    (80_000, 5_300),
    (200_000, 6_000),
    (1_000_000, 7_000),
    (2_000_000, 8_000),
    (5_000_000, 9_000),
    (10_000_000, 9_700),
    (30_000_000, 10_000),
]);

/// data mining, as the VL2 paper measured it and pFabric simulates it
pub const DATA_MINING: Sizes<'static> = Sizes(&[
    (0, 0),
    (180, 1_000),
    (216, 2_000),
    (560, 3_000),
    (900, 4_000),
    (1_100, 5_000),
    (1_870, 6_000),
    (3_160, 7_000),
    (10_000, 8_000),
    (400_000, 9_000),
    (3_160_000, 9_500),
    (100_000_000, 9_800),
    (1_000_000_000, 10_000),
]);

/// a Hadoop cluster at Facebook, as HPCC simulates it
pub const HADOOP: Sizes<'static> = Sizes(&[
    (0, 0),
    (100, 100),
    (200, 200),
    (300, 500),
    (350, 1_500),
    (400, 2_000),
    (500, 3_000),
    (600, 4_000),
    (700, 5_000),
    (1_000, 6_000),
    (2_000, 6_700),
    (7_000, 7_000),
    (30_000, 7_200),
    (50_000, 8_200),
    (80_000, 8_700),
    (120_000, 9_000),
    (300_000, 9_500),
    (1_000_000, 9_750),
    (2_000_000, 9_900),
    (10_000_000, 10_000),
]);

impl<'a> Sizes<'a> {
    /// the distribution through `points`: bytes, and flows of 10,000 that are no larger
    pub fn new(points: &'a [(u64, u32)]) -> Result<Sizes<'a>, SizesError> {
        let ends = (points.first(), points.last());
        if !matches!(ends, (Some((_, 0)), Some((_, WHOLE)))) {
            return Err(SizesError::Ends);
        }
        let rising = |pair: &[(u64, u32)]| pair[0].0 < pair[1].0 && pair[0].1 < pair[1].1;
        if !points.windows(2).all(rising) {
            return Err(SizesError::Order);
        }
        match points.iter().all(|(bytes, _)| *bytes <= LARGEST) {
            true => Ok(Sizes(points)),
            false => Err(SizesError::Large),
        }
    }

    /// 20,000 times the mean size in bytes. a whole number, where the mean may not be
    fn weight(&self) -> u128 {
        let part = |pair: &[(u64, u32)]| {
            u128::from(pair[0].0 + pair[1].0) * u128::from(pair[1].1 - pair[0].1)
        };
        self.0.windows(2).map(part).sum()
    }

    /// mean size in bytes, rounded down
    pub fn mean(&self) -> u64 {
        (self.weight() / u128::from(2 * WHOLE)) as u64
    }

    /// the size no more than `share` in 2^64 of flows are below. never 0 bytes
    pub fn at(&self, share: u64) -> u64 {
        // a point's flows of 10,000, in 2^64
        let scaled = |flows: u32| (u128::from(flows) << 64) / u128::from(WHOLE);
        let share = u128::from(share);
        let above = self.0.partition_point(|(_, flows)| scaled(*flows) <= share);
        let ((less, below), (more, over)) = (self.0[above - 1], self.0[above]);
        let (below, over) = (scaled(below), scaled(over));
        let between = u128::from(more - less) * (share - below) / (over - below);
        (less + between as u64).max(1)
    }

    /// a size
    pub fn draw(&self, random: &mut Random) -> u64 {
        self.at(random.next())
    }
}

/// a time from the exponential distribution of mean `mean`, by von Neumann's method
/// (1951), which compares uniform numbers and takes no logarithm: a first number is
/// kept if the falling run it starts has odd length, and every run of even length adds
/// one mean. a time past 2^64 ps is given as the longest there is
pub fn exponential(mean: Duration, random: &mut Random) -> Duration {
    let mut means = 0u128;
    loop {
        let first = random.next();
        let (mut last, mut odd) = (first, true);
        loop {
            let next = random.next();
            if next >= last {
                break;
            }
            (last, odd) = (next, !odd);
        }
        if odd {
            let part = (u128::from(mean.as_ps()) * u128::from(first)) >> 64;
            let time = u128::from(mean.as_ps()) * means + part;
            return Duration::from_ps(u64::try_from(time).unwrap_or(u64::MAX));
        }
        means += 1;
    }
}

/// a flow to start
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Arrival {
    /// when
    pub at: Time,
    /// number of the sending host
    pub from: u32,
    /// number of the receiving host
    pub to: u32,
    /// payload
    pub bytes: u64,
}

/// stream of a host's arrivals
const ARRIVALS: u32 = u32::MAX - 1;

/// flows that start before `until`, in order of time. every one of `hosts` hosts is a
/// Poisson source of flows with sizes from `sizes`, each to a host drawn evenly from the
/// others. together a host's flows ask for `load` of every 1,000 bits its line of
/// `bits_per_second` can carry. nothing with one host, or no load
pub fn poisson(
    seed: u64,
    hosts: u32,
    sizes: Sizes,
    (bits_per_second, load): (u64, u32),
    until: Time,
) -> Vec<Arrival> {
    // 20,000 mean sizes, times 8 bits, 10^12 ps and 1,000 parts, over 20,000 times the
    // bits a second asked for: the mean time between two flows of a host
    let asked = u128::from(2 * WHOLE) * u128::from(bits_per_second) * u128::from(load);
    if hosts < 2 || asked == 0 {
        return Vec::new();
    }
    let between = sizes.weight() * 8_000_000_000_000_000 / asked;
    let between = Duration::from_ps(u64::try_from(between).unwrap_or(u64::MAX).max(1));
    let mut arrivals = Vec::new();
    for from in 0..hosts {
        let mut random = Random::new(seed, from, ARRIVALS);
        let mut at = Time::ZERO;
        loop {
            match at.checked_add(exponential(between, &mut random)) {
                Some(next) if next < until => at = next,
                _ => break,
            }
            // one of the others: numbers from `from` on stand for the host one above
            let other = random.below(u64::from(hosts - 1)) as u32;
            let to = other + u32::from(other >= from);
            let bytes = sizes.draw(&mut random);
            arrivals.push(Arrival {
                at,
                from,
                to,
                bytes,
            });
        }
    }
    arrivals.sort_by_key(|arrival| (arrival.at, arrival.from));
    arrivals
}

#[cfg(test)]
mod tests {
    use super::*;

    /// the three published distributions are distributions, and their means by hand:
    /// each stretch has half the sum of its two sizes for its share of flows
    #[test]
    fn published_sizes_are_well_formed() {
        for (sizes, mean) in [
            (WEB_SEARCH, 1_711_250),
            (DATA_MINING, 12_658_198),
            (HADOOP, 120_420),
        ] {
            assert_eq!(Sizes::new(sizes.0), Ok(sizes));
            assert_eq!(sizes.mean(), mean);
        }
    }

    #[test]
    fn points_are_checked() {
        assert_eq!(Sizes::new(&[]), Err(SizesError::Ends));
        assert_eq!(Sizes::new(&[(0, 1), (9, WHOLE)]), Err(SizesError::Ends));
        assert_eq!(Sizes::new(&[(0, 0), (9, 9_999)]), Err(SizesError::Ends));
        let flat = [(0, 0), (5, 5_000), (5, WHOLE)];
        assert_eq!(Sizes::new(&flat), Err(SizesError::Order));
        let back = [(0, 0), (5, 5_000), (9, 5_000), (10, WHOLE)];
        assert_eq!(Sizes::new(&back), Err(SizesError::Order));
        let large = [(0, 0), ((1 << 50) + 1, WHOLE)];
        assert_eq!(Sizes::new(&large), Err(SizesError::Large));
        assert!(Sizes::new(&[(0, 0), (1 << 50, WHOLE)]).is_ok());
    }

    /// between two points sizes are spread evenly. half the flows here are below 1,000
    /// bytes, so a quarter are below 500, and three quarters below 2,000
    #[test]
    fn a_size_lies_between_its_two_points() {
        let sizes = Sizes::new(&[(0, 0), (1_000, 5_000), (3_000, WHOLE)]).unwrap();
        assert_eq!(sizes.at(0), 1);
        assert_eq!(sizes.at(1 << 62), 500);
        assert_eq!(sizes.at(1 << 63), 1_000);
        assert_eq!(sizes.at(3 << 62), 2_000);
        assert_eq!(sizes.at(u64::MAX), 2_999);
        assert_eq!(WEB_SEARCH.at(u64::MAX), 29_999_999);
    }

    /// 100,000 times from a mean of 1 us: the mean, and the mean square, which is twice
    /// the square of the mean. 36.79% are above the mean, which is 1/e
    #[test]
    fn times_are_exponential() {
        let mut random = Random::new(7, 0, 0);
        let mean = Duration::from_us(1);
        let times = (0..100_000).map(|_| exponential(mean, &mut random).as_ps());
        let times: Vec<u64> = times.collect();
        let sum: u64 = times.iter().sum();
        let squares: u128 = times.iter().map(|ps| u128::from(*ps).pow(2)).sum();
        let above = times.iter().filter(|ps| **ps > 1_000_000).count();
        assert!(sum.abs_diff(100_000_000_000) < 1_000_000_000, "{sum}");
        let twice = 200_000_000_000_000_000u128;
        assert!(squares.abs_diff(twice) < twice / 50, "{squares}");
        assert!(above.abs_diff(36_788) < 500, "{above}");
    }
}
