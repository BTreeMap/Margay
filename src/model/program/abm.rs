//! active buffer management (ABM; Addanki et al., SIGCOMM 2022). under dynamic thresholds a
//! queue may hold alpha times the free buffer. ABM divides that by the number of congested
//! queues of the same class in the switch, and multiplies it by the share of its link at which
//! the queue drains. packets of a flow's first RTT, which no congestion control holds back,
//! have an alpha of their own

use super::{Asic, Descriptor, Hop, Program, Stages};
use crate::kernel::Duration;
use crate::model::buffer::Alpha;
use std::convert::Infallible;
use std::sync::Arc;

/// `presets` has the values of the paper
#[derive(Clone, Debug)]
pub struct Config<H> {
    /// one for each traffic class of a port
    pub alphas: Arc<[Alpha]>,
    /// whether a packet is one of the first RTT of its flow, and the alpha of those
    pub is_unscheduled: fn(&H) -> bool,
    pub unscheduled_alpha: Alpha,
    /// how often congested queues are counted and drain rates measured: an RTT
    pub interval: Duration,
    /// how far a queue that is not empty is congested, by its bytes and its threshold. in
    /// parts of 1,024
    pub congested: fn(u64, u64) -> u64,
}

/// ABM, over shortest paths, in the buffer that `Network::buffer` gives each switch. it takes
/// the place of `Buffer::alpha`
#[derive(Clone, Debug)]
pub struct Abm<H> {
    config: Config<H>,
    /// by class: congested queues of this switch, one at least, in parts of 1,024
    congested: Vec<u64>,
    /// by port and class
    drained: Vec<Drained>,
    /// intervals are being measured. they stop once one has no packet
    measuring: bool,
    packets: u64,
}

/// a queue over the last interval
#[derive(Clone, Copy, Debug)]
struct Drained {
    /// of its link, in parts of `LINK`. all of it, unless the queue had a packet at both ends
    /// of the interval
    share: u64,
    /// at its end: bytes sent so far, and whether there are more
    sent: u64,
    waits: bool,
}

const LINK: u64 = 1 << 20;

impl<H: Clone> Abm<H> {
    pub fn new(config: Config<H>) -> Abm<H> {
        Abm {
            congested: vec![1_024; config.alphas.len()],
            config,
            drained: Vec::new(),
            measuring: false,
            packets: 0,
        }
    }

    /// bytes that the queue of `class` at `port` may hold
    fn threshold(&self, (port, class): (u32, u8), alpha: Alpha, free: u64) -> u64 {
        let class = usize::from(class);
        let queue = port as usize * self.congested.len() + class;
        let drained = self.drained.get(queue);
        let share = drained.map_or(LINK, |drained| drained.share);
        alpha.of(free) * share / self.congested[class] / (LINK / 1_024)
    }

    fn measure<X: Asic<H, Self>>(&mut self, asic: &mut X) {
        let (classes, free) = (self.config.alphas.len(), free_buffer(asic));
        let mut congested = vec![0; classes];
        let mut queues = Vec::with_capacity(asic.ports() as usize * classes);
        for number in 0..asic.ports() {
            let sent = asic.registers(number).clone();
            let port = asic.port(number);
            let most = port.speed().bytes(self.config.interval);
            for (class, alpha) in (0..).zip(self.config.alphas.iter()) {
                let queued = port.class_queue_length(class);
                let waits = queued > 0;
                if waits {
                    let threshold = self.threshold((number, class), *alpha, free);
                    congested[usize::from(class)] += (self.config.congested)(queued, threshold);
                }
                let sent = sent.get(usize::from(class)).copied().unwrap_or(0);
                let share = match self.drained.get(queues.len()) {
                    Some(before) if before.waits && waits => (sent - before.sent) * LINK / most,
                    _ => LINK,
                };
                queues.push(Drained {
                    share: share.min(LINK),
                    sent,
                    waits,
                });
            }
        }
        self.congested = congested.iter().map(|count| 1_024.max(*count)).collect();
        self.drained = queues;
    }
}

fn free_buffer<H: Clone, X: Asic<H, Abm<H>>>(asic: &mut X) -> u64 {
    asic.free_buffer().expect("ABM manages a shared buffer")
}

impl<H: Clone> Program<H> for Abm<H> {
    type Shim = ();
    type Message = Infallible;
    /// an interval ends that began with so many packets
    type Timer = u64;
    type Input = Infallible;
    type Record = Infallible;
    /// bytes sent, by class
    type Registers = Vec<u64>;

    const STAGES: Stages = Stages::NONE.ingress().egress();
    const PICKS_NEXT_HOPS: bool = false;
    const FLOWS_BY_ENTROPY: bool = false;

    fn ingress<X: Asic<H, Self>>(&mut self, _: u32, mut packet: Descriptor<()>, asic: &mut X) {
        if !std::mem::replace(&mut self.measuring, true) {
            self.measure(asic);
            asic.timer(self.config.interval, self.packets);
        }
        self.packets += 1;
        let Some(port) = asic.route(&mut packet) else {
            return asic.unroutable(packet);
        };
        let class = packet.class();
        let header = asic.header(&packet);
        let alpha = match header.is_some_and(|header| (self.config.is_unscheduled)(header)) {
            true => self.config.unscheduled_alpha,
            false => self.config.alphas[usize::from(class)],
        };
        let threshold = self.threshold((port, class), alpha, free_buffer(asic));
        asic.enqueue(port, packet, threshold);
    }

    fn timer<X: Asic<H, Self>>(&mut self, packets: u64, asic: &mut X) {
        self.measure(asic);
        self.measuring = self.packets > packets;
        if self.measuring {
            asic.timer(self.config.interval, self.packets);
        }
    }

    fn egress<P: Hop<H, ()>>(sent: &mut Vec<u64>, hop: &mut P) {
        let packet = hop.packet();
        let class = usize::from(packet.class());
        if sent.len() <= class {
            sent.resize(class + 1, 0);
        }
        sent[class] += u64::from(packet.bytes());
    }
}
