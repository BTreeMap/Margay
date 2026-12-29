//! when a port need not look at a queue. Verus proves what stands beside the code, and other
//! compilers skip that (docs/proof.md)

#[cfg(verus_keep_ghost)]
use vstd::prelude::*;

#[cfg(verus_keep_ghost)]
verus! {

/// a packet of a class: when it comes, and when the wire takes it
struct Packet {
    comes: int,
    leaves: int,
    bytes: int,
}

/// what so many bytes take on a link that takes `eight` for 8. rounded down
pub(super) open spec fn takes(eight: int, bytes: int) -> int {
    bytes * eight / 8
}

spec fn sum(packets: Seq<Packet>, from: int, to: int) -> int
    decreases to - from,
{
    if to <= from { 0 } else { sum(packets, from, to - 1) + packets[to - 1].bytes }
}

/// one class of a port, first in, first out. the wire takes one packet at a time. others may go
/// in between. the first `kept` wait already as the first of all leaves
spec fn in_turn(eight: int, packets: Seq<Packet>, kept: int) -> bool {
    &&& eight > 0 && 0 <= kept <= packets.len()
    &&& forall|i: int| 0 <= i < packets.len() ==> (#[trigger] packets[i]).bytes >= 0
    &&& forall|i: int| 0 < i < packets.len() ==>
        packets[i - 1].leaves + takes(eight, packets[i - 1].bytes) <= (#[trigger] packets[i]).leaves
}

/// what `is_short` compares
pub(super) open spec fn short(
    eight: int, wait: int, most: int, count: int, limit: int,
) -> bool {
    wait + takes(eight, 2 * most) + count < takes(eight, limit)
}

/// no packet that comes waits for longer than `wait`, none is larger than `most`, and those kept
/// fit into `wait`
spec fn within(eight: int, packets: Seq<Packet>, kept: int, wait: int, most: int) -> bool {
    &&& takes(eight, sum(packets, 0, kept)) <= wait
    &&& forall|i: int| kept <= i < packets.len() ==>
        (#[trigger] packets[i]).leaves - packets[i].comes <= wait
    &&& forall|i: int| 0 <= i < packets.len() ==> (#[trigger] packets[i]).bytes <= most
}

/// what leaves before `to` fits into the time until that leaves. each time is rounded down, by
/// less than 1
proof fn fits(eight: int, packets: Seq<Packet>, kept: int, from: int, to: int)
    requires
        in_turn(eight, packets, kept),
        0 <= from <= to < packets.len(),
    ensures
        sum(packets, from, to) * eight
            <= 8 * (packets[to].leaves - packets[from].leaves) + 7 * (to - from),
    decreases to - from,
{
    if from < to {
        fits(eight, packets, kept, from, to - 1);
        let last = packets[to - 1];
        assert(packets[to].leaves >= last.leaves + takes(eight, last.bytes));
        let (before, all) = (sum(packets, from, to - 1), last.bytes * eight);
        assert((before + last.bytes) * eight == before * eight + all) by (nonlinear_arith)
            requires all == last.bytes * eight;
        assert(8 * (all / 8) + 7 >= all);
    }
}

/// some of the packets are no more bytes than all
proof fn part(packets: Seq<Packet>, from: int, to: int, all: int)
    requires
        0 <= from <= to <= all <= packets.len(),
        forall|i: int| 0 <= i < packets.len() ==> (#[trigger] packets[i]).bytes >= 0,
    ensures
        0 <= sum(packets, from, to) <= sum(packets, 0, all),
    decreases all, to - from,
{
    if to < all {
        part(packets, from, to, all - 1);
    } else if from < to {
        part(packets, from, to - 1, all - 1);
    } else if all > 0 {
        part(packets, 0, all - 1, all - 1);
    }
}

/// the theorem. as packet `at` comes, the class has those from `first` on, which leaves no
/// sooner. as `at` leaves, it has those after it up to `last`, which has come by then. with one
/// more packet on the wire, and `at` itself where it comes, this is never more than `limit`
proof fn none_finds_or_leaves_many(
    eight: int, packets: Seq<Packet>, kept: int, wait: int, most: int, limit: int,
)
    requires
        in_turn(eight, packets, kept),
        within(eight, packets, kept, wait, most),
        short(eight, wait, most, packets.len() as int, limit),
    ensures
        forall|first: int, at: int| 0 <= first <= at < packets.len() && kept <= at
            && packets[at].comes <= packets[first].leaves ==>
            #[trigger] sum(packets, first, at) + 2 * most <= limit,
        forall|at: int, last: int| 0 <= at < last < packets.len()
            && (last < kept || packets[last].comes <= packets[at].leaves) ==>
            #[trigger] sum(packets, at + 1, last + 1) + most <= limit,
{
    let count = packets.len() as int;
    assert forall|bytes: int| #[trigger] (bytes * eight) <= 8 * wait + 7 * count implies
        bytes + 2 * most <= limit
    by {
        let (two, all) = (2 * most * eight, limit * eight);
        assert(8 * (two / 8) + 7 >= two && 8 * (all / 8) <= all);
        assert(bytes * eight + two < all + 8);
        assert(bytes + 2 * most <= limit) by (nonlinear_arith)
            requires bytes * eight + 2 * most * eight <= limit * eight, eight > 0;
    }
    assert forall|first: int, at: int| 0 <= first <= at < packets.len() && kept <= at
        && packets[at].comes <= packets[first].leaves implies
        #[trigger] sum(packets, first, at) + 2 * most <= limit
    by {
        fits(eight, packets, kept, first, at);
        assert(packets[at].leaves - packets[at].comes <= wait);
        assert(sum(packets, first, at) * eight <= 8 * wait + 7 * count);
    }
    assert forall|at: int, last: int| 0 <= at < last < packets.len()
        && (last < kept || packets[last].comes <= packets[at].leaves) implies
        #[trigger] sum(packets, at + 1, last + 1) + most <= limit
    by {
        if last < kept {
            let (some, all) = (sum(packets, at + 1, last + 1), sum(packets, 0, kept));
            part(packets, at + 1, last + 1, kept);
            assert(some * eight <= all * eight) by (nonlinear_arith)
                requires some <= all, eight > 0;
            assert(8 * (all * eight / 8) + 7 >= all * eight);
            assert(some * eight <= 8 * wait + 7 * count);
            assert(packets[at].bytes <= most);
        } else {
            fits(eight, packets, kept, at + 1, last);
            fits(eight, packets, kept, at, at + 1);
            part(packets, at, at + 1, count);
            assert(packets[last].leaves - packets[last].comes <= wait);
            assert(sum(packets, at + 1, last) * eight <= 8 * wait + 7 * count);
            assert(packets[last].bytes <= most);
        }
    }
}

} // verus!

/// `count` packets of one class come or wait, each for no longer than `wait` and none larger than
/// `most` bytes. whether none finds or leaves more than `limit` bytes. it is given by the time
/// that these take, as 8 bytes take `eight`
#[cfg_attr(verus_keep_ghost, verus_spec(is_short =>
    requires
        0 < eight,
        wait + 2 * most * eight + count <= u64::MAX,
    ensures
        forall|limit: int| #[trigger] takes(eight as int, limit) == limit_takes ==>
            is_short == short(eight as int, wait as int, most as int, count as int, limit),
))]
#[inline(always)]
pub(super) fn is_short(eight: u64, wait: u64, most: u64, count: u64, limit_takes: u64) -> bool {
    #[cfg(verus_keep_ghost)]
    proof! {
        assert(2 * most <= 2 * most * eight) by (nonlinear_arith) requires eight > 0;
    }
    wait + 2 * most * eight / 8 + count < limit_takes
}

#[cfg(test)]
mod tests {
    use super::is_short;

    /// what the theorem says, without Verus: all runs of 4 packets in small numbers, the first
    /// of which may wait already
    #[test]
    fn no_packet_finds_or_leaves_more_than_the_limit() {
        let (mut runs, mut short) = (0, 0);
        for code in 0..3_u32.pow(9) {
            let digit = |nth: u32| u64::from(code / 3_u32.pow(nth) % 3);
            let eight = [3, 8, 13][digit(0) as usize];
            let kept = digit(1) as usize;
            let bytes: Vec<u64> = (2..6).map(|nth| 1 + 3 * digit(nth)).collect();
            let takes = |bytes: u64| bytes * eight / 8;
            // what waits is there as the first of all leaves
            let (mut came, mut free) = ([0; 4], 5 * (kept as u64).min(1));
            for at in kept.max(1)..4 {
                came[at] = came[at - 1] + 2 * digit(5 + at as u32);
            }
            let mut left = [0; 4];
            for at in 0..4 {
                left[at] = free.max(came[at]);
                free = left[at] + takes(bytes[at]);
            }
            let waits = (kept..4).map(|at| left[at] - came[at]).max();
            let wait = waits.unwrap().max(takes(bytes[..kept].iter().sum()));
            let most = *bytes.iter().max().unwrap();
            for limit in 0..60 {
                runs += 1;
                if !is_short(eight, wait, most, 4, takes(limit)) {
                    continue;
                }
                short += 1;
                for at in 0..4 {
                    let found: u64 = (0..at)
                        .filter(|first| came[at] <= left[*first])
                        .map(|first| bytes[first])
                        .sum();
                    assert!(at < kept || found + 2 * most <= limit, "{code}");
                    let behind: u64 = (at + 1..4)
                        .filter(|last| *last < kept || came[*last] <= left[at])
                        .map(|last| bytes[last])
                        .sum();
                    assert!(behind + most <= limit, "{code}");
                }
            }
        }
        assert!(short > runs / 10, "{short} of {runs}");
    }
}
