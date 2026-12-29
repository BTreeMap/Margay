//! DRILL (Ghorbani et al., SIGCOMM 2017): every switch sends every packet to the shortest of
//! a few of its queues, some picked at random and some it kept in mind

use super::{Asic, PacketOf, Program, Stages};
use crate::model::packet::SwitchId;
use std::collections::BTreeMap;
use std::convert::Infallible;

#[derive(Clone, Debug)]
pub struct Drill {
    /// d: queues picked at random for each packet
    samples: u32,
    /// m: shortest queues kept in mind
    memory: usize,
    /// per switch a packet may be for, the ports kept in mind, shortest queue first
    kept: BTreeMap<SwitchId, Vec<u32>>,
}

impl Drill {
    pub fn new(samples: u32, memory: u32) -> Drill {
        assert!(samples + memory > 0, "a packet needs a queue");
        Drill {
            samples,
            memory: memory as usize,
            kept: BTreeMap::new(),
        }
    }
}

impl<H> Program<H> for Drill {
    type Shim = ();
    type Message = Infallible;
    type Timer = Infallible;
    type Input = Infallible;
    type Record = Infallible;
    type PortState = ();

    const STAGES: Stages = Stages::Pipelines;
    const FLOWS_BY_ENTROPY: bool = false;

    fn ingress<X: Asic<H, Self>>(&mut self, _: u32, packet: PacketOf<H, Self>, asic: &mut X) {
        let count = asic.next_hops(packet.dst).len();
        if count < 2 {
            return asic.forward(packet);
        }
        let ports = self.kept.entry(packet.dst.switch()).or_default();
        let known = ports.len();
        // with nothing kept in mind yet, one more
        let samples = self.samples.max(u32::from(known == 0)).min(count as u32);
        while ports.len() < known + samples as usize {
            let pick = asic.random().below(count as u64) as usize;
            let port = asic.next_hops(packet.dst)[pick];
            if !ports[known..].contains(&port) {
                ports.push(port);
            }
        }
        // the sort is stable: one kept in mind goes before one as short
        ports.sort_by_key(|port| asic.ports()[*port as usize].queue_length());
        let port = ports[0];
        ports.dedup();
        ports.truncate(self.memory);
        asic.send(port, packet);
    }
}
