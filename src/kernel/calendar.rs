//! which nodes each pass visits (see `plan`)

use super::bounds::{Bounds, NEAR, Visit};
use super::wheel::Wheel;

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
    /// bit `pass % NEAR`: that pass has a visit, or had one
    filled: u64,
    /// places, for later passes
    far: Wheel<u32>,
}

impl Calendar {
    /// `nodes`: by place. `last`: the greatest lag of any node, on this thread or not
    pub(super) fn new((step, last): (u64, u64), phases: usize, nodes: Vec<Visit>) -> Calendar {
        let words = nodes.len().div_ceil(64);
        let none = || (0, vec![0; words].into_boxed_slice());
        Calendar {
            bounds: Bounds::new(0, step, last),
            nodes,
            pass: 0,
            phases,
            near: (0..NEAR as usize * phases).map(|_| none()).collect(),
            filled: 0,
            far: Wheel::default(),
        }
    }

    /// passes start anew. nothing is to come before `base`
    pub(super) fn restart(&mut self, base: u64) {
        (self.bounds.base, self.pass) = (base, 0);
        for (count, places) in &mut self.near {
            *count = 0;
            places.fill(0);
        }
        self.filled = 0;
        self.far.clear();
    }

    /// by place
    pub(super) fn visits(&self) -> &[Visit] {
        &self.nodes
    }

    fn slot(&self, pass: u64, phase: u32) -> usize {
        (pass % NEAR) as usize * self.phases + phase as usize
    }

    #[inline(always)]
    pub(super) fn add(&mut self, place: u32, pass: u64) {
        if pass >= self.pass + NEAR {
            return self.far.put(pass, place);
        }
        let slot = self.slot(pass, self.nodes[place as usize].phase);
        let (count, places) = &mut self.near[slot];
        let (word, bit) = (&mut places[place as usize / 64], 1 << (place % 64));
        // it is set for a node that was put off to this pass, came sooner, and comes again
        *count += u32::from(*word & bit == 0);
        *word |= bit;
        self.filled |= 1 << (pass % NEAR);
    }

    /// the first pass from `pass` on that visits a node
    pub(super) fn soonest(&self, pass: u64) -> Option<u64> {
        // those behind the one in progress are of passes ahead
        let behind = self.filled.rotate_right((pass % NEAR) as u32);
        let ahead = behind & (u64::MAX >> (pass - self.pass));
        match ahead {
            0 => self.far.soonest(),
            ahead => Some(pass + u64::from(ahead.trailing_zeros())),
        }
    }

    /// goes on to `pass`. there is nothing to visit in the passes before it
    pub(super) fn turn(&mut self, pass: u64) {
        if pass > self.pass {
            self.filled &= !(1 << (self.pass % NEAR));
        }
        self.pass = pass;
        let last = pass + NEAR - 1;
        if !self.far.skips(last) {
            let mut far = std::mem::take(&mut self.far);
            far.take(last, |pass, place| self.add(place, pass));
            self.far = far;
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
