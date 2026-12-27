//! routes that follow the schedule of optical circuits, as in Opera: a packet takes a
//! shortest path over the circuits that will last until it has crossed them. the first
//! switch writes down in which time slice the packet came, and the others keep to the
//! routes of that slice

use super::{Asic, PacketOf, Program};
use crate::kernel::{Duration, Time};
use crate::model::packet::Packet;
use crate::model::routes::Routes;
use std::convert::Infallible;
use std::sync::Arc;

/// the routes of every switch in every time slice, in which the circuits stay as they are.
/// made by `Network::routing_schedule`. the default has none
#[derive(Default)]
pub struct RoutingSchedule {
    /// the slices start over after this
    pub(in crate::model) cycle: Duration,
    /// where each slice begins, within the cycle. what comes before the first is in the last
    pub(in crate::model) starts: Vec<Duration>,
    /// per slice, by switch number
    pub(in crate::model) routes: Vec<Vec<Routes>>,
}

impl RoutingSchedule {
    /// how many a cycle has
    pub fn slices(&self) -> usize {
        self.starts.len()
    }

    /// the one that `now` is in
    pub fn slice(&self, now: Time) -> u32 {
        let within = Duration::from_ps(now.as_ps() % self.cycle.as_ps());
        let after = self.starts.partition_point(|start| *start <= within);
        (after.checked_sub(1).unwrap_or(self.slices() - 1)) as u32
    }

    /// the port at which `packet` leaves `switch` by the routes of `slice`. in place of a
    /// turn under `Multipath::RoundRobin` its entropy value counts
    pub fn port<C>(&self, slice: u32, switch: u32, packet: &mut Packet<C>) -> Option<u32> {
        let mut turn = packet.entropy as u16;
        self.routes[slice as usize][switch as usize].after(packet, &mut turn)
    }
}

#[derive(Clone, Default)]
pub struct ScheduledRouting(pub Arc<RoutingSchedule>);

impl<H> Program<H> for ScheduledRouting {
    /// the slice in which the packet came. none at the first switch
    type Shim = Option<u32>;
    type Message = Infallible;
    type Timer = Infallible;
    type Input = Infallible;
    type Record = Infallible;
    type Egress = ();

    fn packet<X: Asic<H, Self>>(&mut self, _: u32, mut packet: PacketOf<H, Self>, asic: &mut X) {
        let ScheduledRouting(schedule) = self;
        let Some((_, shim)) = packet.header.transport() else {
            return;
        };
        let slice = *shim.get_or_insert_with(|| schedule.slice(asic.now()));
        match schedule.port(slice, asic.switch(), &mut packet) {
            Some(port) => {
                asic.send(port, packet);
            }
            None => asic.unroutable(packet),
        }
    }
}
