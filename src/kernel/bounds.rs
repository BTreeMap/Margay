//! how far the passes of `Parallel` take each node, and over which edges no message can come
//! late then. the functions are what runs. Verus proves what stands beside them, and other
//! compilers skip that (docs/proof.md)

#[cfg(verus_keep_ghost)]
use vstd::prelude::*;

/// when in a pass a node is visited, and how far it is behind those that run furthest
#[cfg_attr(verus_keep_ghost, verus_verify)]
#[derive(Clone, Copy)]
pub(super) struct Visit {
    pub(super) phase: u32,
    pub(super) lag: u64,
}

/// how many passes ahead the calendar has a bit for each node
#[cfg_attr(verus_keep_ghost, verus_verify)]
pub(super) const NEAR: u64 = 64;

/// 2^63. no event is at this time or later, so there is room above the number of any pass: for
/// `NEAR` more, and for `u64::MAX`, which stands for none
#[cfg_attr(verus_keep_ghost, verus_verify)]
pub(super) const END: u64 = 0x8000_0000_0000_0000;

#[cfg(verus_keep_ghost)]
verus! {

/// after so many passes a node has got its events up to this time, that not included, and none
/// from it on
pub(super) open spec fn run(step: int, visit: Visit, passes: int) -> int {
    let past = step * passes - visit.lag;
    if past < 0 { 0 } else { past }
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
        run(bounds.step as int, from, pass) <= sent,
        sent + delay <= arrives,
        arrives < run(bounds.step as int, to, due + 1),
    ensures
        due >= had(pass, after),
{
    assert(in_time(bounds.step as int, from, to, delay, after, pass));
    if due < had(pass, after) {
        grows(bounds.step as int, due + 1, had(pass, after));
    }
}

} // verus!

/// whether `value`, which a node says, is `least` or more, and before `END`: one comparison, as
/// the others are less than 0 with a sign
#[cfg_attr(verus_keep_ghost, verus_spec(is_from =>
    requires least < END,
    ensures is_from == (least <= value < END),
))]
#[inline(always)]
pub(super) fn is_from(least: u64, value: u64) -> bool {
    #[cfg(verus_keep_ghost)]
    proof! {
        assert(least < 0x8000_0000_0000_0000u64 ==> (
            (value as i64) >= (least as i64)
                <==> least <= value && value < 0x8000_0000_0000_0000u64
        )) by (bit_vector);
    }
    value as i64 >= least as i64
}

/// whether no message over an edge can come late. `after`: a pass visits `to` after `from`
#[cfg_attr(verus_keep_ghost, verus_spec(safe =>
    ensures safe ==> forall|pass: int| pass >= 0 ==>
        #[trigger] in_time(step as int, from, to, delay as int, after, pass),
))]
pub(super) fn is_safe(step: u64, from: Visit, to: Visit, delay: u64, after: bool) -> bool {
    let further = if after { 0 } else { step };
    let safe = from.lag as u128 + further as u128 <= to.lag as u128 + delay as u128;
    #[cfg(verus_keep_ghost)]
    proof! {
        assert forall|pass: int| safe && pass >= 0 implies
            #[trigger] in_time(step as int, from, to, delay as int, after, pass)
        by {
            assert(step * (pass + 1) == step * pass + step) by (nonlinear_arith);
        }
    }
    safe
}

/// the bounds of all passes
#[cfg_attr(verus_keep_ghost, verus_verify)]
#[derive(Clone, Copy)]
pub(super) struct Bounds {
    pub(super) step: u64,
    /// no `lag` is greater
    pub(super) last: u64,
    /// `u64::MAX / step`
    pub(super) inverse: u64,
}

#[cfg_attr(verus_keep_ghost, verus_verify)]
impl Bounds {
    #[cfg_attr(verus_keep_ghost, verus_spec(bounds =>
        requires step >= 1,
        ensures
            bounds.is_whole(),
            bounds.step == step,
            bounds.last == last,
    ))]
    pub(super) fn new(step: u64, last: u64) -> Bounds {
        let inverse = u64::MAX / step;
        Bounds {
            step,
            last,
            inverse,
        }
    }

    /// the pass that covers `time` at a node of that `Visit::lag`
    #[cfg_attr(verus_keep_ghost, verus_spec(pass =>
        requires
            self.is_whole(),
            self.step < END,
            time < END,
            lag < END,
        ensures
            forall|visit: Visit| visit.lag == lag ==> {
                &&& #[trigger] run(self.step as int, visit, pass as int) <= time
                &&& time < run(self.step as int, visit, pass + 1)
            },
    ))]
    #[inline(always)]
    pub(super) fn pass_of(&self, lag: u64, time: u64) -> u64 {
        self.pass_until(lag, time).0
    }

    /// the pass that covers `time` at a node of that `Visit::lag`, and the first time after it
    #[cfg_attr(verus_keep_ghost, verus_spec(covers =>
        requires
            self.is_whole(),
            self.step < END,
            time < END,
            lag < END,
        ensures
            forall|visit: Visit| visit.lag == lag ==> {
                &&& #[trigger] run(self.step as int, visit, covers.0 as int) <= time
                &&& time < covers.1 == run(self.step as int, visit, covers.0 + 1)
            },
    ))]
    #[inline(always)]
    pub(super) fn pass_until(&self, lag: u64, time: u64) -> (u64, u64) {
        // `beyond / step` for every message: 2 products take less time than a division
        let beyond = time + lag;
        #[cfg(verus_keep_ghost)]
        proof! {
            product_fits(beyond, self.inverse);
            near_quotient(beyond as int, self.step as int, self.inverse as int);
            assert(0x1_0000_0000_0000_0000 == 1u128 << 64) by (bit_vector);
        }
        let pass = (beyond as u128 * self.inverse as u128 / 0x1_0000_0000_0000_0000) as u64;
        #[cfg(verus_keep_ghost)]
        proof! { steps(self.step as int, pass as int); }
        let rest = beyond - pass * self.step;
        if rest >= self.step {
            (pass + 1, time + (self.step - (rest - self.step)))
        } else {
            (pass, time + (self.step - rest))
        }
    }

    /// up to when `pass` takes a node, that time not included, if one adds `Visit::lag`
    #[cfg_attr(verus_keep_ghost, verus_spec(end =>
        ensures
            end == capped(self.step * (pass + 1)),
            forall|visit: Visit| self.step * (pass + 1) >= visit.lag ==>
                #[trigger] run(self.step as int, visit, pass + 1) + visit.lag
                    == self.step * (pass + 1),
    ))]
    pub(super) fn end(&self, pass: u64) -> u64 {
        #[cfg(verus_keep_ghost)]
        proof! { no_overflow(self.step, pass); }
        cap(self.step as u128 * (pass as u128 + 1))
    }

    /// `pass`, to be in progress
    #[cfg_attr(verus_keep_ghost, verus_spec(now =>
        ensures now.is_of(*self), now.pass == pass,
    ))]
    pub(super) fn now(&self, pass: u64) -> Now {
        let begin = if pass == 0 { 0 } else { self.end(pass - 1) };
        #[cfg(verus_keep_ghost)]
        proof! {
            assert(self.step * 0 == 0) by (nonlinear_arith);
        }
        Now {
            pass,
            begin,
            end: self.end(pass),
        }
    }

    /// the last time that every node has run to after `pass`
    #[cfg_attr(verus_keep_ghost, verus_spec(covered =>
        ensures covered is Some ==> forall|visit: Visit| visit.lag <= self.last ==>
            covered->0 < #[trigger] run(self.step as int, visit, pass + 1),
    ))]
    pub(super) fn covered(&self, pass: u64) -> Option<u64> {
        #[cfg(verus_keep_ghost)]
        proof! { no_overflow(self.step, pass); }
        let end = self.step as u128 * (pass as u128 + 1);
        if end <= self.last as u128 {
            None
        } else {
            Some(cap(end - self.last as u128 - 1))
        }
    }
}

/// a pass, when it begins and when it ends, as `Bounds::end` says
#[cfg_attr(verus_keep_ghost, verus_verify)]
#[derive(Clone, Copy)]
pub(super) struct Now {
    pub(super) pass: u64,
    pub(super) begin: u64,
    pub(super) end: u64,
}

#[cfg_attr(verus_keep_ghost, verus_verify)]
impl Now {
    /// the first and the last time that this pass covers at a node, if it does any
    #[cfg_attr(verus_keep_ghost, verus_spec(window =>
        with Ghost(bounds): Ghost<Bounds>, Ghost(visit): Ghost<Visit>
        requires
            self.is_of(bounds),
            lag < END,
            visit.lag == lag,
            run(bounds.step as int, visit, self.pass + 1) > 0,
            run(bounds.step as int, visit, self.pass as int) < END,
        ensures
            window.0 == run(bounds.step as int, visit, self.pass as int),
            window.1 < END,
            window.1 + 1 == run(bounds.step as int, visit, self.pass + 1)
                || window.1 + 1 == END < run(bounds.step as int, visit, self.pass + 1),
    ))]
    #[inline(always)]
    pub(super) fn window(&self, lag: u64) -> (u64, u64) {
        let end = self.end - lag;
        let from = self.begin.saturating_sub(lag);
        (from, if end > END { END - 1 } else { end - 1 })
    }
}

#[cfg(verus_keep_ghost)]
verus! {

impl Bounds {
    pub(super) open spec fn is_whole(self) -> bool {
        self.step >= 1 && self.inverse == u64::MAX / self.step
    }
}

impl Now {
    pub(super) open spec fn is_of(self, bounds: Bounds) -> bool {
        &&& self.begin == capped(bounds.step * self.pass)
        &&& self.end == capped(bounds.step * (self.pass + 1))
    }
}

} // verus!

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

proof fn grows(step: int, a: int, b: int)
    ensures step >= 0 && a <= b ==> step * a <= step * b,
{
    assert(step >= 0 && a <= b ==> step * a <= step * b) by (nonlinear_arith);
}

proof fn steps(step: int, pass: int)
    ensures
        step * pass == pass * step,
        step * (pass + 1) == pass * step + step,
        step * (pass + 2) == pass * step + 2 * step,
        (pass + 2) * step == pass * step + 2 * step,
{
    assert(step * pass == pass * step) by (nonlinear_arith);
    assert(step * (pass + 1) == pass * step + step) by (nonlinear_arith);
    assert(step * (pass + 2) == pass * step + 2 * step) by (nonlinear_arith);
    assert((pass + 2) * step == pass * step + 2 * step) by (nonlinear_arith);
}

proof fn product_fits(a: u64, b: u64)
    ensures 0 <= a * b <= u64::MAX * u64::MAX,
{
    assert(0 <= a * b <= u64::MAX * u64::MAX) by (nonlinear_arith)
        requires 0 <= a <= u64::MAX, 0 <= b <= u64::MAX;
}

/// a quotient by way of the inverse is right or 1 too small
proof fn near_quotient(a: int, b: int, inverse: int)
    requires
        0 <= a <= u64::MAX,
        1 <= b <= u64::MAX,
        inverse == u64::MAX as int / b,
    ensures
        ({
            let near = a * inverse / 0x1_0000_0000_0000_0000;
            0 <= near <= a && near * b <= a < (near + 2) * b
        }),
{
    let m: int = 0x1_0000_0000_0000_0000;
    let near = a * inverse / m;
    assert(inverse * b <= m - 1 < (inverse + 1) * b) by (nonlinear_arith)
        requires b >= 1, inverse == (m - 1) / b, m == 0x1_0000_0000_0000_0000int;
    assert(0 <= inverse) by (nonlinear_arith)
        requires b >= 1, m - 1 < (inverse + 1) * b, m == 0x1_0000_0000_0000_0000int;
    assert(0 <= a * inverse) by (nonlinear_arith)
        requires 0 <= a, 0 <= inverse;
    assert(near * m <= a * inverse < (near + 1) * m && 0 <= near) by (nonlinear_arith)
        requires 0 <= a * inverse, near == a * inverse / m, m == 0x1_0000_0000_0000_0000int;
    assert(near * b <= a) by (nonlinear_arith)
        requires
            near * m <= a * inverse, inverse * b <= m - 1, 0 <= a, b >= 1, 0 <= near,
            m == 0x1_0000_0000_0000_0000int;
    assert(a < (near + 2) * b) by (nonlinear_arith)
        requires
            a * inverse < (near + 1) * m, m <= (inverse + 1) * b, 0 <= a < m, b >= 1,
            m == 0x1_0000_0000_0000_0000int;
    assert(near <= a) by (nonlinear_arith)
        requires near * b <= a, b >= 1, 0 <= near;
}

proof fn no_overflow(step: u64, pass: u64)
    ensures 0 <= step * (pass + 1) <= u64::MAX * u64::MAX + u64::MAX,
{
    assert(0 <= step * (pass + 1) <= u64::MAX * u64::MAX + u64::MAX) by (nonlinear_arith);
}

} // verus!

#[cfg(test)]
mod tests {
    use super::*;

    fn run(step: u64, visit: Visit, passes: u64) -> u64 {
        (step * passes).saturating_sub(visit.lag)
    }

    /// what the proofs say, tried on small numbers: a second way to find out, should the
    /// prover be wrong
    #[test]
    fn an_edge_is_safe_if_no_message_over_it_comes_late() {
        let visits = || (0..7).map(|lag| Visit { phase: 0, lag });
        for (step, delay, after) in (1..6).flat_map(|step| {
            (1..8).flat_map(move |delay| [(step, delay, false), (step, delay, true)])
        }) {
            for (from, to) in visits().flat_map(|from| visits().map(move |to| (from, to))) {
                // against 40 passes
                let in_time = |pass| {
                    let had = if after { pass } else { pass + 1 };
                    run(step, from, pass) + delay >= run(step, to, had)
                };
                assert_eq!(is_safe(step, from, to, delay, after), (0..40).all(in_time));
            }
        }
    }

    #[test]
    fn every_time_is_in_one_pass() {
        for (step, lag) in (1..6).flat_map(|step| (0..9).map(move |lag| (step, lag))) {
            let visit = Visit { phase: 0, lag };
            let bounds = Bounds::new(step, 8);
            for time in 0..60 {
                let pass = bounds.pass_of(lag, time);
                let ends = [pass, pass + 1].map(|passes| run(step, visit, passes));
                assert!((ends[0]..ends[1]).contains(&time));
                assert!(time + lag < bounds.end(pass));
                assert!(pass == 0 || time + lag >= bounds.end(pass - 1));
                assert_eq!(bounds.now(pass).window(lag), (ends[0], ends[1] - 1));
                if let Some(covered) = bounds.covered(pass) {
                    let last = Visit { phase: 0, lag: 8 };
                    assert_eq!(covered + 1, run(step, last, pass + 1));
                }
            }
        }
        let far = Bounds::new(1 << 40, 0);
        assert_eq!(far.end(1 << 40), u64::MAX);
        assert_eq!(far.covered(1 << 40), Some(u64::MAX));
    }

    #[test]
    fn a_pass_is_a_quotient_up_to_where_time_ends() {
        let steps = [1, 2, 3, 7, 270_000, (1 << 40) + 1, END - 1, END, u64::MAX];
        let times = [0, 1, 2, 6, 7, 269_999, 270_000, 1 << 40, END - 2, END - 1];
        for (step, time, lag) in (steps.iter())
            .flat_map(|step| times.map(|time| times.map(|lag| (*step, time, lag))))
            .flatten()
        {
            assert_eq!(Bounds::new(step, 0).pass_of(lag, time), (time + lag) / step);
        }
        let last = Bounds::new(END - 1, 0);
        assert_eq!(last.now(1).window(7), (END - 8, END - 1));
    }
}
