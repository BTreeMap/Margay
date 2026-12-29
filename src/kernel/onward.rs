//! messages that a node sends on, many at a time

use super::bounds::follows;
use super::inbox::{Group, Place};
use super::node::{InEdge, OutEdge, Outbox};
use super::time::Time;

/// a message of a group, sent on as it is there now
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Onward {
    /// when it leaves, and when it arrives
    pub now: Time,
    pub arrival: Time,
    pub place: Place,
}

/// fewer are sent one by one
const MANY: usize = 3;

impl<M: Copy, B, R> Outbox<M, B, R> {
    /// `send` for each of them, in this order
    #[inline(always)]
    pub fn send_on(&mut self, edge: OutEdge, group: &Group<M>, mut onward: &[Onward]) {
        while let [first, others @ ..] = onward {
            // the first of a visit goes where none went before
            let item = group.items()[first.place.index()].at(0);
            self.send((first.now, first.arrival), edge, &item.message, item.body);
            onward = others;
            if others.len() >= MANY {
                onward = &others[self.send_run(edge, group, others)..];
            }
        }
    }

    /// sends the first of them that go where the last message over the edge went, and returns
    /// how many. none if one of these breaks a rule
    #[inline(never)]
    fn send_run(&mut self, edge: OutEdge, group: &Group<M>, onward: &[Onward]) -> usize {
        let Some(edge) = self.edges.open(&self.at, edge) else {
            return 0;
        };
        let is_near = |next: &Onward| next.arrival.as_ps() < edge.until;
        let count = match onward.last() {
            Some(last) if is_near(last) => onward.len(),
            _ => onward.partition_point(is_near),
        };
        let Some(list) = self.cells.list_for(edge.slot, count) else {
            return 0;
        };
        // all that the loop needs, where it is at hand
        let (items, rank) = (group.items(), InEdge(edge.to.rank));
        let (from, least, base) = (self.from, edge.minimum, edge.base);
        // while it is right, `last` is at least `least`
        let (mut last, mut is_right) = (edge.last, edge.last >= least);
        let before = list.len();
        list.extend(onward[..count].iter().map(|next| {
            let (now, arrival) = (next.now.as_ps(), next.arrival.as_ps());
            // `Edges::again`
            is_right &= (now >= from) & follows(now, arrival, least, last);
            last = arrival;
            // a copy of all of it takes less than one of what stays
            let mut item = items[next.place.index()];
            // before the base only if it breaks a rule
            item.after = arrival.wrapping_sub(base) as u32;
            item.from = rank;
            item
        }));
        if !is_right {
            list.truncate(before);
            return 0;
        }
        edge.last = last;
        count
    }
}
