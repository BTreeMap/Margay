//! which nodes each pass visits (see `plan`)

use super::bounds::{Bounds, NEAR, Visit};
use std::cmp::Reverse;
use std::collections::BinaryHeap;

#[derive(Clone)]
pub(super) struct Calendar {
    pub(super) bounds: Bounds,
    /// per place
    nodes: Vec<Visit>,
    /// the pass in progress, or the last
    pass: u64,
    phases: usize,
    /// for passes `pass..pass + NEAR`, by `pass % NEAR` and phase: how many nodes, and a bit
    /// for each place in `words` words
    near: Vec<(u32, Box<[u64]>)>,
    /// later passes: pass, place
    far: BinaryHeap<Reverse<(u64, u32)>>,
}

impl Calendar {
    /// `nodes`: by place
    pub(super) fn new(step: u64, phases: usize, nodes: Vec<Visit>) -> Calendar {
        let words = nodes.len().div_ceil(64);
        let none = || (0, vec![0; words].into_boxed_slice());
        let bounds = Bounds {
            base: 0,
            step,
            farthest: nodes.iter().map(|visit| visit.reach).max().unwrap_or(0),
        };
        Calendar {
            bounds,
            nodes,
            pass: 0,
            phases,
            near: (0..NEAR as usize * phases).map(|_| none()).collect(),
            far: BinaryHeap::new(),
        }
    }

    /// passes start anew. nothing is to come before `base`
    pub(super) fn restart(&mut self, base: u64) {
        (self.bounds.base, self.pass) = (base, 0);
        for (count, places) in &mut self.near {
            *count = 0;
            places.fill(0);
        }
        self.far.clear();
    }

    /// the last time that `pass` covers at `place`, which it visits
    pub(super) fn limit(&self, place: u32, pass: u64) -> u64 {
        self.bounds.limit(self.nodes[place as usize], pass)
    }

    /// the first pass that covers `time` at `place`, and the first time that it covers there
    pub(super) fn pass_of(&self, place: u32, time: u64) -> (u64, u64) {
        self.bounds.pass_of(self.nodes[place as usize], time)
    }

    fn slot(&self, pass: u64, phase: u32) -> usize {
        (pass % NEAR) as usize * self.phases + phase as usize
    }

    #[inline(always)]
    pub(super) fn add(&mut self, place: u32, pass: u64) {
        if pass >= self.pass + NEAR {
            return self.far.push(Reverse((pass, place)));
        }
        let slot = self.slot(pass, self.nodes[place as usize].phase);
        let (count, places) = &mut self.near[slot];
        let (word, bit) = (&mut places[place as usize / 64], 1 << (place % 64));
        // it is set for a node that was put off to this pass, came sooner, and comes again
        *count += u32::from(*word & bit == 0);
        *word |= bit;
    }

    /// the first pass from `pass` on that visits a node
    pub(super) fn soonest(&self, pass: u64) -> Option<u64> {
        let visits = |pass: &u64| {
            let first = self.slot(*pass, 0);
            (self.near[first..first + self.phases].iter()).any(|(count, _)| *count > 0)
        };
        let near = (pass..self.pass + NEAR).find(visits);
        near.or_else(|| self.far.peek().map(|Reverse((pass, _))| *pass))
    }

    /// goes on to `pass`. there is nothing to visit in the passes before it
    pub(super) fn turn(&mut self, pass: u64) {
        self.pass = pass;
        while let Some(Reverse((later, place))) = self.far.peek().copied()
            && later < pass + NEAR
        {
            self.far.pop();
            self.add(place, later);
        }
    }

    /// takes the first place from `from` on that the pass in progress visits in `phase`. a
    /// visit may add others behind it
    #[inline(always)]
    pub(super) fn visit(&mut self, phase: u32, from: u32) -> Option<u32> {
        let slot = self.slot(self.pass, phase);
        let (count, places) = &mut self.near[slot];
        if *count == 0 {
            return None;
        }
        let mut word = from as usize / 64;
        let mut bits = *places.get(word)? & (u64::MAX << (from % 64));
        while bits == 0 {
            word += 1;
            bits = *places.get(word)?;
        }
        let bit = bits.trailing_zeros();
        places[word] &= !(1 << bit);
        *count -= 1;
        Some(word as u32 * 64 + bit)
    }
}
