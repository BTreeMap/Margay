//! flowlets, and LetFlow (Vanini et al., NSDI 2017). a flow that pauses for longer than the
//! delays of its paths differ can go on over another path in order. LetFlow then picks one
//! at random: a flow on a crowded path pauses more often, and so leaves it more often

use super::{Asic, PacketOf, Program};
use crate::kernel::{Duration, Time};
use crate::model::packet::{Address, Packet};
use crate::rapid;
use std::convert::Infallible;

/// the port that each flow left a switch by. as in hardware the table has a fixed size, and
/// flows whose hash is the same share an entry
#[derive(Clone, Debug)]
pub struct FlowletTable {
    /// a pause longer than this ends a flowlet
    gap: Duration,
    size: usize,
    /// empty until the first packet: most switches never pick
    table: Vec<Option<(Time, u32)>>,
}

impl FlowletTable {
    /// `size` entries, rounded up to a power of two
    pub fn new(gap: Duration, size: usize) -> FlowletTable {
        FlowletTable {
            gap,
            size: size.next_power_of_two(),
            table: Vec::new(),
        }
    }

    /// the port for `packet`. at the start of a flowlet `pick` says which, given that of the
    /// one before
    #[inline]
    pub fn port<C>(
        &mut self,
        now: Time,
        packet: &Packet<C>,
        pick: impl FnOnce(Option<u32>) -> u32,
    ) -> u32 {
        if self.table.is_empty() {
            self.table = vec![None; self.size];
        }
        let address = |host: Address| u64::from(host.switch) << 32 | u64::from(host.port);
        let (src, dst) = (address(packet.src), address(packet.dst));
        let hash = rapid::hash(&[src, dst, packet.entropy.into()], 0);
        let entry = &mut self.table[hash as usize & (self.size - 1)];
        let port = match *entry {
            Some((last, port)) if now - last <= self.gap => port,
            before => pick(before.map(|(_, port)| port)),
        };
        *entry = Some((now, port));
        port
    }
}

#[derive(Clone, Debug)]
pub struct LetFlow(pub FlowletTable);

impl<H> Program<H> for LetFlow {
    type Shim = ();
    type Message = Infallible;
    type Timer = Infallible;
    type Input = Infallible;
    type Record = Infallible;
    type Egress = ();

    fn packet<X: Asic<H, Self>>(&mut self, _: u32, packet: PacketOf<H, Self>, asic: &mut X) {
        let count = asic.next_hops(packet.dst).len() as u64;
        if count < 2 {
            return asic.forward(packet);
        }
        let port = self.0.port(asic.now(), &packet, |_| {
            let pick = asic.random().below(count) as usize;
            asic.next_hops(packet.dst)[pick]
        });
        asic.send(port, packet);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::packet::{Ecn, Trim};

    #[test]
    fn a_flow_moves_only_after_a_pause() {
        let packet = |entropy| Packet {
            dst: Address { switch: 1, port: 0 },
            src: Address { switch: 0, port: 0 },
            bytes: 1_000,
            entropy,
            rank: 0,
            class: 0,
            ecn: Ecn::NotEct,
            trim: Trim::Never,
            header: (),
        };
        let us = |us| Time::ZERO + Duration::from_us(us);
        let mut flowlets = FlowletTable::new(Duration::from_us(100), 1_000);
        let first = flowlets.port(us(0), &packet(1), |before| {
            assert_eq!(before, None);
            3
        });
        assert_eq!(first, 3);
        // each packet within the gap of the one before
        for at in [60, 160, 260] {
            assert_eq!(flowlets.port(us(at), &packet(1), |_| unreachable!()), 3);
        }
        assert_eq!(flowlets.port(us(261), &packet(2), |_| 5), 5);
        let later = flowlets.port(us(361), &packet(1), |before| before.unwrap() + 1);
        assert_eq!(later, 4);
        assert_eq!(flowlets.table.len(), 1_024);
    }
}
