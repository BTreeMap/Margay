//! which ports of a switch have something to send, and when

use super::NO_PORT;
use crate::kernel::Time;
use crate::model::port::Port;
use std::cmp::Reverse;
use std::collections::BinaryHeap;

#[derive(Clone)]
pub(super) struct Departures {
    /// a bit for each port that may have something to send
    waiting: Box<[u64]>,
    /// of a visit that runs one port after the other: those that are still to be run
    pub left: Box<[u64]>,
    /// of a visit in order of time: the ports that are due in it, the first on top. time, and
    /// port in the last 32 bits
    due: BinaryHeap<Reverse<u128>>,
    until: Time,
}

/// the numbers of the bits that are set
fn ones(words: &[u64]) -> impl Iterator<Item = u32> {
    (0..).zip(words).flat_map(|(word, bits)| {
        let mut rest = *bits;
        std::iter::from_fn(move || {
            let bit = rest.trailing_zeros();
            rest &= rest.wrapping_sub(1);
            (bit < u64::BITS).then_some(word * u64::BITS + bit)
        })
    })
}

impl Departures {
    pub fn new(ports: usize) -> Departures {
        Departures {
            waiting: vec![0; ports.div_ceil(64)].into(),
            left: vec![0; ports.div_ceil(64)].into(),
            due: BinaryHeap::new(),
            until: Time::ZERO,
        }
    }

    /// `port` is next due at this time
    #[inline(always)]
    pub fn set(&mut self, port: u32, due: Time) {
        let (word, bit) = (port as usize / 64, port % 64);
        self.waiting[word] = self.waiting[word] & !(1 << bit) | u64::from(due < Time::MAX) << bit;
    }

    /// `port` may have something to send
    #[inline(always)]
    pub fn expect(&mut self, port: u32) {
        self.waiting[port as usize / 64] |= 1 << (port % 64);
    }

    /// all ports that may have something to send are still to be run
    #[inline(always)]
    pub fn leave_all(&mut self) {
        self.left.copy_from_slice(&self.waiting);
    }

    /// a visit in order of time begins, or goes on in it
    pub fn begin<G: Copy>(&mut self, until: Time, ports: &[Port<G>]) {
        self.until = until;
        self.due.clear();
        for port in ones(&self.waiting) {
            let due = ports[port as usize].due();
            if due <= until {
                self.due.push(Departures::key(due, port));
            }
        }
    }

    #[inline(always)]
    fn key(time: Time, port: u32) -> Reverse<u128> {
        Reverse(u128::from(time.as_ps()) << u32::BITS | u128::from(port))
    }

    /// `port` is due at `time`, in a visit in order of time
    #[inline(always)]
    pub fn push(&mut self, time: Time, port: u32) {
        self.expect(port);
        if time <= self.until {
            self.due.push(Departures::key(time, port));
        }
    }

    /// when the first is due in this visit
    #[inline(always)]
    pub fn next(&self) -> Time {
        let time = |Reverse(key): &Reverse<u128>| Time::from_ps((key >> u32::BITS) as u64);
        self.due.peek().map_or(Time::MAX, time)
    }

    /// takes it
    #[inline(always)]
    pub fn pop(&mut self) -> u32 {
        self.due.pop().map_or(NO_PORT, |Reverse(key)| key as u32)
    }

    /// when the first port is due after the visit
    pub fn end<G: Copy>(&mut self, ports: &[Port<G>]) -> Time {
        let mut next = Time::MAX;
        for word in 0..self.waiting.len() {
            let mut rest = self.waiting[word];
            while rest != 0 {
                let bit = rest & rest.wrapping_neg();
                rest ^= bit;
                let due = ports[word * 64 + bit.trailing_zeros() as usize].due();
                if due == Time::MAX {
                    self.waiting[word] ^= bit;
                }
                next = next.min(due);
            }
        }
        next
    }
}
