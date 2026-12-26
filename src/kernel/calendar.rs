//! which nodes each pass visits (see `plan`)

use super::plan::Visit;
use std::cmp::Reverse;
use std::collections::BinaryHeap;

#[derive(Clone)]
pub(super) struct Calendar {
    base: u64,
    step: u64,
    /// per place
    nodes: Vec<Visit>,
    /// the greatest `reach`
    farthest: u64,
    /// the pass in progress, or the last
    pass: u64,
    phases: usize,
    /// for passes `pass..pass + NEAR`, by `pass % NEAR` and phase: how many nodes, and a bit
    /// for each place in `words` words
    near: Vec<(u32, Box<[u64]>)>,
    /// later passes: pass, place
    far: BinaryHeap<Reverse<(u64, u32)>>,
}

const NEAR: u64 = 16;

impl Calendar {
    /// `nodes`: by place
    pub(super) fn new(step: u64, phases: usize, nodes: Vec<Visit>) -> Calendar {
        let words = nodes.len().div_ceil(64);
        let none = || (0, vec![0; words].into_boxed_slice());
        Calendar {
            base: 0,
            step,
            farthest: nodes.iter().map(|visit| visit.reach).max().unwrap_or(0),
            nodes,
            pass: 0,
            phases,
            near: (0..NEAR as usize * phases).map(|_| none()).collect(),
            far: BinaryHeap::new(),
        }
    }

    /// passes start anew. nothing is to come before `base`
    pub(super) fn restart(&mut self, base: u64) {
        (self.base, self.pass) = (base, 0);
        for (count, places) in &mut self.near {
            *count = 0;
            places.fill(0);
        }
        self.far.clear();
    }

    /// after `passes`, a node that begins has run up to this
    fn after(&self, passes: u64) -> u128 {
        u128::from(self.step) * u128::from(passes) + u128::from(self.base)
    }

    /// the last time that `pass` covers at `place`, which it visits
    pub(super) fn limit(&self, place: u32, pass: u64) -> u64 {
        let Visit { late, reach, .. } = self.nodes[place as usize];
        let end = self.after(pass - u64::from(late)) + u128::from(reach);
        u64::try_from(end - 1).unwrap_or(u64::MAX)
    }

    /// the last time that every node has run to after `pass`
    pub(super) fn covered(&self, pass: u64) -> Option<u64> {
        let end = self.after(pass.checked_sub(1)?).checked_sub(1)?;
        Some(u64::try_from(end).unwrap_or(u64::MAX))
    }

    /// the first time that is no concern of `pass` or of the `NEAR` passes after it
    pub(super) fn horizon(&self, pass: u64) -> u64 {
        let end = self.after(pass.saturating_add(NEAR)) + u128::from(self.farthest);
        u64::try_from(end).unwrap_or(u64::MAX)
    }

    /// the first pass whose horizon is not before `time`
    pub(super) fn sees(&self, time: u64) -> u64 {
        let after = (time - self.base).saturating_sub(self.farthest);
        after.div_ceil(self.step).saturating_sub(NEAR)
    }

    /// the first pass that covers `time` at `place`, and the first time that needs it
    pub(super) fn pass_of(&self, place: u32, time: u64) -> (u64, u64) {
        let Visit { late, reach, .. } = self.nodes[place as usize];
        let after = (time - self.base).checked_sub(reach);
        let (steps, from) = after.map_or((0, 0), |after| {
            let steps = after / self.step;
            (steps + 1, self.base + reach + steps * self.step)
        });
        (steps + u64::from(late), from)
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
