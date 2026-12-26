//! routes that follow the schedule of optical circuits, as in Opera: a packet takes a
//! shortest path over the circuits that will last until it has crossed them. the first
//! switch writes down in which part of the schedule the packet came, and the others keep to
//! the routes of that part

use super::{Asic, PacketOf, Program};
use crate::kernel::{Duration, Time};
use crate::model::packet::Packet;
use crate::model::routes::Routes;
use std::convert::Infallible;
use std::sync::Arc;

/// the routes of every switch at every moment of a schedule. made by `Network::timetable`.
/// the default has none
#[derive(Default)]
pub struct Timetable {
    /// the schedule starts over after this
    pub(in crate::model) cycle: Duration,
    /// where each part begins, within the cycle. what comes before the first is in the last
    pub(in crate::model) starts: Vec<Duration>,
    /// per part, by switch number
    pub(in crate::model) routes: Vec<Vec<Routes>>,
}

impl Timetable {
    /// parts of the schedule, each with routes of its own
    pub fn parts(&self) -> usize {
        self.starts.len()
    }

    /// the part that `now` is in
    pub fn part(&self, now: Time) -> u32 {
        let within = Duration::from_ps(now.as_ps() % self.cycle.as_ps());
        let after = self.starts.partition_point(|start| *start <= within);
        (after.checked_sub(1).unwrap_or(self.parts() - 1)) as u32
    }

    /// the port at which `packet` leaves `switch` by the routes of `part`. in place of a
    /// turn under `Multipath::RoundRobin` its entropy value counts
    pub fn port<C>(&self, part: u32, switch: u32, packet: &mut Packet<C>) -> Option<u32> {
        let mut turn = packet.entropy as u16;
        self.routes[part as usize][switch as usize].after(packet, &mut turn)
    }
}

#[derive(Clone, Default)]
pub struct Scheduled(pub Arc<Timetable>);

impl<H> Program<H> for Scheduled {
    /// the part of the schedule in which the packet came. none at the first switch
    type Shim = Option<u32>;
    type Message = Infallible;
    type Timer = Infallible;
    type Input = Infallible;
    type Record = Infallible;
    type Egress = ();

    fn packet<X: Asic<H, Self>>(&mut self, _: u32, mut packet: PacketOf<H, Self>, asic: &mut X) {
        let Scheduled(timetable) = self;
        let Some(carried) = packet.header.carried() else {
            return;
        };
        let part = *(carried.shim).get_or_insert_with(|| timetable.part(asic.now()));
        match timetable.port(part, asic.number(), &mut packet) {
            Some(port) => asic.send(port, packet),
            None => asic.unroutable(packet),
        }
    }
}
