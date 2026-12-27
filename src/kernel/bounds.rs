//! how far the passes of `Parallel` take each node, and over which edges no message can come
//! late then. the functions are what runs. Verus proves what stands beside them, and other
//! compilers skip that (docs/proof.md)

#[cfg(verus_keep_ghost)]
use vstd::prelude::*;

/// when in a pass a node is visited, and how far it runs
#[cfg_attr(verus_keep_ghost, verus_verify)]
#[derive(Clone, Copy)]
pub(super) struct Visit {
    pub(super) phase: u32,
    /// it is a pass behind the nodes that begin
    pub(super) late: bool,
    pub(super) reach: u64,
}

/// how many passes ahead a message is kept with its node
#[cfg_attr(verus_keep_ghost, verus_verify)]
pub(super) const NEAR: u64 = 16;

/// 2^63. no event is at this time or later, so there is room above the number of any pass: for
/// `NEAR` more, and for `u64::MAX`, which stands for none
#[cfg_attr(verus_keep_ghost, verus_verify)]
pub(super) const END: u64 = 0x8000_0000_0000_0000;

#[cfg(verus_keep_ghost)]
verus! {

/// after so many passes a node has got its events up to this long after `base`, that time
/// not included, and none from it on
pub(super) open spec fn run(step: int, visit: Visit, passes: int) -> int {
    let steps = passes - 1 - if visit.late { 1int } else { 0 };
    if steps < 0 { 0 } else { step * steps + visit.reach }
}

/// passes that `to` has had when `from` sends in `pass`. `after`: a pass visits `to` after
/// `from`
pub(super) open spec fn had(pass: int, after: bool) -> int {
    pass + if after { 0int } else { 1 }
}

/// a message sent in `pass`, which takes `delay` at least, arrives where `to` has not run yet
pub(super) open spec fn in_time(
    step: int, from: Visit, to: Visit, delay: int, after: bool, pass: int,
) -> bool {
    run(step, from, pass) + delay >= run(step, to, had(pass, after))
}

/// the theorem. `from` has an event in `pass`, at `sent`, and sends a message, which is due in
/// the pass that covers its arrival. over an edge that `is_safe`, `to` has not had that pass
proof fn no_message_comes_late(
    bounds: Bounds, from: Visit, to: Visit, delay: int, after: bool,
    pass: int, sent: int, arrives: int, due: int,
)
    requires
        forall|pass: int| pass >= 0 ==>
            #[trigger] in_time(bounds.step as int, from, to, delay, after, pass),
        pass >= 0,
        bounds.base + run(bounds.step as int, from, pass) <= sent,
        sent + delay <= arrives,
        arrives < bounds.base + run(bounds.step as int, to, due + 1),
    ensures
        due >= had(pass, after),
{
    assert(in_time(bounds.step as int, from, to, delay, after, pass));
    if due < had(pass, after) {
        never_back(bounds.step as int, to, due + 1, had(pass, after));
    }
}

} // verus!

/// whether no message over an edge can come late. `after`: a pass visits `to` after `from`
#[cfg_attr(verus_keep_ghost, verus_spec(safe =>
    ensures safe ==> forall|pass: int| pass >= 0 ==>
        #[trigger] in_time(step as int, from, to, delay as int, after, pass),
))]
pub(super) fn is_safe(step: u64, from: Visit, to: Visit, delay: u64, after: bool) -> bool {
    // from the third pass on both nodes go one step a pass, so three passes decide
    let safe = is_safe_in(0, step, from, to, delay, after)
        && is_safe_in(1, step, from, to, delay, after)
        && is_safe_in(2, step, from, to, delay, after);
    #[cfg(verus_keep_ghost)]
    proof! {
        assert forall|pass: int| safe && pass > 2 implies
            #[trigger] in_time(step as int, from, to, delay as int, after, pass)
        by {
            a_step_a_pass(step as int, from, 2, pass - 2);
            a_step_a_pass(step as int, to, had(2, after), pass - 2);
        }
    }
    safe
}

#[cfg_attr(verus_keep_ghost, verus_spec(safe =>
    requires pass <= 2,
    ensures safe == in_time(step as int, from, to, delay as int, after, pass as int),
))]
fn is_safe_in(pass: u64, step: u64, from: Visit, to: Visit, delay: u64, after: bool) -> bool {
    let had = if after { pass } else { pass + 1 };
    has_run(step, from, pass) + delay as u128 >= has_run(step, to, had)
}

#[cfg_attr(verus_keep_ghost, verus_spec(past =>
    ensures past == run(step as int, visit, passes as int), past <= u64::MAX * u64::MAX + u64::MAX,
))]
fn has_run(step: u64, visit: Visit, passes: u64) -> u128 {
    match passes.checked_sub(1 + visit.late as u64) {
        None => 0,
        Some(steps) => {
            #[cfg(verus_keep_ghost)]
            proof! { no_overflow(step, steps); }
            step as u128 * steps as u128 + visit.reach as u128
        }
    }
}

/// the bounds of all passes
#[cfg_attr(verus_keep_ghost, verus_verify)]
#[derive(Clone, Copy)]
pub(super) struct Bounds {
    /// nothing is to come before it when the first pass begins
    pub(super) base: u64,
    pub(super) step: u64,
    /// no `reach` is greater
    pub(super) farthest: u64,
}

#[cfg_attr(verus_keep_ghost, verus_verify)]
impl Bounds {
    /// the first pass that covers `time` at a node, and the first time that it covers there
    #[cfg_attr(verus_keep_ghost, verus_spec(found =>
        requires
            self.step >= 1,
            self.base <= time < END,
            visit.late ==> visit.reach >= 1,
        ensures
            found.1 == self.base + run(self.step as int, visit, found.0 as int),
            found.1 <= time < self.base + run(self.step as int, visit, found.0 + 1),
            found.0 + NEAR < u64::MAX,
    ))]
    pub(super) fn pass_of(&self, visit: Visit, time: u64) -> (u64, u64) {
        let first = visit.late as u64;
        match (time - self.base).checked_sub(visit.reach) {
            None => (first, self.base),
            Some(beyond) => {
                let steps = beyond / self.step;
                #[cfg(verus_keep_ghost)]
                proof! { divided(beyond, self.step); }
                (
                    steps + 1 + first,
                    self.base + visit.reach + self.step * steps,
                )
            }
        }
    }

    /// the last time that `pass` covers at a node that has events in it
    #[cfg_attr(verus_keep_ghost, verus_spec(last =>
        requires pass < u64::MAX, self.base + run(self.step as int, visit, pass + 1) >= 1,
        ensures last == capped(self.base + run(self.step as int, visit, pass + 1) - 1),
    ))]
    pub(super) fn limit(&self, visit: Visit, pass: u64) -> u64 {
        let end = self.base as u128 + has_run(self.step, visit, pass + 1);
        cap(end - 1)
    }

    /// the last time that every node has run to after `pass`
    #[cfg_attr(verus_keep_ghost, verus_spec(last =>
        ensures last is Some ==> forall|visit: Visit|
            last->0 < self.base + #[trigger] run(self.step as int, visit, pass + 1),
    ))]
    pub(super) fn covered(&self, pass: u64) -> Option<u64> {
        if pass == 0 {
            return None;
        }
        let steps = pass - 1;
        #[cfg(verus_keep_ghost)]
        proof! {
            no_overflow(self.step, steps);
            grows(self.step as int, steps as int, steps + 1);
        }
        let end = self.base as u128 + self.step as u128 * steps as u128;
        if end == 0 { None } else { Some(cap(end - 1)) }
    }

    /// no node gets an event past this in `pass`
    #[cfg_attr(verus_keep_ghost, verus_spec(last =>
        requires self.step >= 1,
        ensures
            last == self.horizon_of(pass as int),
            forall|visit: Visit| visit.reach <= self.farthest ==>
                capped(self.base + #[trigger] run(self.step as int, visit, pass + 1)) <= last,
    ))]
    pub(super) fn horizon(&self, pass: u64) -> u64 {
        let steps = pass.saturating_add(NEAR);
        #[cfg(verus_keep_ghost)]
        proof! {
            no_overflow(self.step, steps);
            grows(self.step as int, pass - 1, pass as int);
            grows(self.step as int, pass as int, steps as int);
            grows(self.step as int, steps as int, pass + NEAR);
            assert(steps == u64::MAX ==> self.step * steps >= u64::MAX) by (nonlinear_arith)
                requires self.step >= 1;
        }
        cap(self.base as u128 + self.step as u128 * steps as u128 + self.farthest as u128)
    }

    /// the first pass whose horizon is not before `time`. in none before it has a node got past
    /// `time`
    #[cfg_attr(verus_keep_ghost, verus_spec(pass =>
        requires self.step >= 1, self.base <= time < END,
        ensures
            forall|other: int| other >= 0 ==>
                (time <= #[trigger] self.horizon_of(other) <==> pass <= other),
            forall|visit: Visit, before: int| visit.reach <= self.farthest && before < pass ==>
                self.base + #[trigger] run(self.step as int, visit, before + 1) <= time,
    ))]
    pub(super) fn sees(&self, time: u64) -> u64 {
        let past = (time - self.base).saturating_sub(self.farthest);
        let Some(last) = past.checked_sub(1) else {
            return 0;
        };
        let steps = last / self.step + 1;
        let pass = steps.saturating_sub(NEAR);
        #[cfg(verus_keep_ghost)]
        proof! {
            divided(last, self.step);
            assert forall|other: int| other >= 0 implies
                (time <= #[trigger] self.horizon_of(other) <==> pass <= other)
            by {
                grows(self.step as int, steps as int, other + NEAR);
                grows(self.step as int, other + NEAR, steps - 1);
            }
            assert forall|visit: Visit, before: int|
                visit.reach <= self.farthest && before < pass implies
                self.base + #[trigger] run(self.step as int, visit, before + 1) <= time
            by {
                grows(self.step as int, before - 1, before);
                grows(self.step as int, before, steps - 1);
            }
        }
        pass
    }
}

#[cfg_attr(verus_keep_ghost, verus_spec(least =>
    ensures least == capped(time as int),
))]
fn cap(time: u128) -> u64 {
    if time <= u64::MAX as u128 {
        time as u64
    } else {
        u64::MAX
    }
}

#[cfg(verus_keep_ghost)]
verus! {

pub(super) open spec fn capped(time: int) -> int {
    if time <= u64::MAX { time } else { u64::MAX as int }
}

impl Bounds {
    pub(super) open spec fn horizon_of(self, pass: int) -> int {
        capped(self.base + self.step * (pass + NEAR) + self.farthest)
    }
}

proof fn never_back(step: int, visit: Visit, passes: int, later: int)
    requires step >= 0, passes <= later,
    ensures run(step, visit, passes) <= run(step, visit, later),
{
    let steps = passes - 1 - if visit.late { 1int } else { 0 };
    assert(steps >= 0 ==> 0 <= step * steps) by (nonlinear_arith) requires step >= 0;
    grows(step, steps, steps + later - passes);
    grows(step, 0, steps + later - passes);
}

proof fn a_step_a_pass(step: int, visit: Visit, passes: int, more: int)
    requires passes >= 2, more >= 0,
    ensures run(step, visit, passes + more) == run(step, visit, passes) + step * more,
{
    let steps = passes - 1 - if visit.late { 1int } else { 0 };
    assert(step * (steps + more) == step * steps + step * more) by (nonlinear_arith);
}

proof fn grows(step: int, a: int, b: int)
    ensures step >= 0 && a <= b ==> step * a <= step * b,
{
    assert(step >= 0 && a <= b ==> step * a <= step * b) by (nonlinear_arith);
}

proof fn divided(a: u64, b: u64)
    requires b >= 1,
    ensures b * (a / b) <= a < b * (a / b + 1), 0 <= a / b <= a,
{
    assert(b * (a / b) <= a < b * (a / b + 1) && 0 <= a / b <= a) by (nonlinear_arith)
        requires b >= 1, a >= 0;
}

proof fn no_overflow(a: u64, b: u64)
    ensures 0 <= a * b <= u64::MAX * u64::MAX,
{
    assert(0 <= a * b <= u64::MAX * u64::MAX) by (nonlinear_arith)
        requires 0 <= a <= u64::MAX, 0 <= b <= u64::MAX;
}

} // verus!

#[cfg(test)]
mod tests {
    use super::*;

    fn run(step: i128, visit: Visit, passes: i128) -> i128 {
        match passes - 1 - i128::from(visit.late) {
            steps if steps < 0 => 0,
            steps => step * steps + i128::from(visit.reach),
        }
    }

    fn visits() -> impl Iterator<Item = Visit> {
        let visit = |(reach, late)| Visit {
            phase: 0,
            late,
            reach,
        };
        let on_time = (0..8).map(|reach| (reach, false));
        on_time.chain((1..8).map(|reach| (reach, true))).map(visit)
    }

    /// what the proofs say, tried on small numbers: a second way to find out, should the
    /// prover be wrong
    #[test]
    fn small_numbers_agree_with_the_proofs() {
        for (step, base) in (1..6).flat_map(|step| [(step, 0), (step, 3)]) {
            let bounds = Bounds {
                base,
                step,
                farthest: 7,
            };
            let run = |visit, passes: u64| {
                (i128::from(base) + run(step.into(), visit, passes.into())) as u64
            };
            for visit in visits() {
                for time in base..base + 60 {
                    let (pass, from) = bounds.pass_of(visit, time);
                    assert_eq!(from, run(visit, pass));
                    assert!(from <= time && time < run(visit, pass + 1));
                    assert_eq!(bounds.limit(visit, pass), run(visit, pass + 1) - 1);
                    let sees = bounds.sees(time);
                    assert!(time <= bounds.horizon(sees));
                    assert!(sees == 0 || bounds.horizon(sees - 1) < time);
                    assert!((0..sees).all(|pass| run(visit, pass + 1) <= time));
                }
                for pass in 0..40 {
                    let covered = bounds.covered(pass);
                    assert!(covered.is_none_or(|last| last < run(visit, pass + 1)));
                    assert!(run(visit, pass + 1) <= bounds.horizon(pass));
                }
            }
        }
    }

    /// against 40 passes
    #[test]
    fn three_passes_decide_whether_an_edge_is_safe() {
        let mut safe = 0;
        for (from, to) in visits().flat_map(|from| visits().map(move |to| (from, to))) {
            for (step, delay) in (1..6).flat_map(|step| (0..12).map(move |delay| (step, delay))) {
                for after in [false, true] {
                    let run = |visit, passes: u64| run(step.into(), visit, passes.into());
                    let in_time = |pass| {
                        run(from, pass) + i128::from(delay) >= run(to, pass + u64::from(!after))
                    };
                    let all = (0..40).all(in_time);
                    assert_eq!(is_safe(step, from, to, delay, after), all);
                    safe += u32::from(all);
                }
            }
        }
        assert!(safe > 1_000, "{safe} of {}", 15 * 15 * 5 * 12 * 2);
    }

    #[test]
    fn the_greatest_numbers_do_not_overflow() {
        let visit = |late| Visit {
            phase: 0,
            late,
            reach: u64::MAX,
        };
        for (base, step) in [(0, u64::MAX), (END - 1, 1), (END - 1, u64::MAX)] {
            let bounds = Bounds {
                base,
                step,
                farthest: u64::MAX,
            };
            for late in [false, true] {
                assert_eq!(bounds.limit(visit(late), u64::MAX - 1), u64::MAX);
                assert!(!is_safe(step, visit(late), visit(late), 0, false));
                bounds.pass_of(visit(late), END - 1);
            }
            assert_eq!(bounds.horizon(u64::MAX), u64::MAX);
            assert_eq!(bounds.covered(u64::MAX), Some(u64::MAX));
            assert_eq!(bounds.sees(END - 1), 0);
        }
        // the last event, in passes of 1 ps
        let bounds = Bounds {
            base: 0,
            step: 1,
            farthest: 1,
        };
        for late in [false, true] {
            let (reach, phase) = (1, 0);
            let (pass, from) = bounds.pass_of(Visit { phase, late, reach }, END - 1);
            assert_eq!(from, END - 1);
            assert!(pass + NEAR < u64::MAX);
        }
    }
}
