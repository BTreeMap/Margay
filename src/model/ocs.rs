//! an optical circuit switch: light in at a port leaves at its peer, or is lost.
//! simplified: a packet is heard at its last bit, so nothing behind the switch cuts through

use super::port::Speed;
use super::{Event, Record};
use crate::kernel::{Duration, Incoming, Outbox, Outgoing, Source, Time};

/// one port of an optical circuit switch
#[derive(Clone, Copy, Debug)]
pub struct Fiber {
    pub speed: Speed,
    /// bytes before each packet on the link in
    pub preamble: u32,
    /// from this port to the queue at its far end
    pub delay: Duration,
    /// what the receiver at its far end needs once light returns
    pub lock: Duration,
}

/// a circuit, seen from one of its two ports
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
struct Circuit {
    peer: u32,
    /// packets that begin earlier are lost
    since: Time,
}

#[derive(Clone, Debug)]
struct Port {
    fiber: Fiber,
    circuit: Option<Circuit>,
    /// the last circuit that ended after light had returned on it, and when it ended.
    /// one is enough: a packet passes on an ended circuit only at the moment it ended, and
    /// of the circuits that end at one moment only the one made before it was lit
    was: Option<(Circuit, Time)>,
}

/// what an optical circuit switch has done so far
#[derive(Clone, Copy, PartialEq, Eq, Default, Debug)]
pub struct OcsCounters {
    /// packets that crossed
    pub packets: u64,
    /// packets that met no circuit, or a dark one
    pub lost: u64,
}

/// an optical circuit switch
#[derive(Clone, Debug)]
pub struct Ocs {
    reconfiguration: Duration,
    ports: Vec<Port>,
    counters: OcsCounters,
}

impl Ocs {
    /// a switch with these ports, none joined
    pub fn new(reconfiguration: Duration, fibers: Vec<Fiber>) -> Ocs {
        let port = |fiber| Port {
            fiber,
            circuit: None,
            was: None,
        };
        Ocs {
            reconfiguration,
            ports: fibers.into_iter().map(port).collect(),
            counters: OcsCounters::default(),
        }
    }

    /// the port `port` is joined to
    pub fn peer(&self, port: u32) -> Option<u32> {
        Some(self.ports.get(port as usize)?.circuit?.peer)
    }

    /// what it has done so far
    pub fn counters(&self) -> OcsCounters {
        self.counters
    }

    /// the same switch with `a` and `b` joined before the run: lit, and locked
    pub(super) fn connected(mut self, a: u32, b: u32) -> Ocs {
        self.connect(Time::ZERO, (a, b), None);
        self
    }

    fn reconfigure(&mut self, now: Time, port: u32, peer: Option<u32>) {
        match peer {
            Some(peer) => self.connect(now, (port, peer), Some(now + self.reconfiguration)),
            None => self.disconnect(now, port),
        }
    }

    /// each of `a` and `b` leaves the peer it had. light returns at `lit`. joined
    /// already, they stay as they are
    fn connect(&mut self, now: Time, (a, b): (u32, u32), lit: Option<Time>) {
        if a == b || a.max(b) as usize >= self.ports.len() || self.peer(a) == Some(b) {
            return;
        }
        for (port, peer) in [(a, b), (b, a)] {
            self.disconnect(now, port);
            let lock = self.ports[peer as usize].fiber.lock;
            let since = lit.map_or(Time::ZERO, |lit| lit + lock);
            self.ports[port as usize].circuit = Some(Circuit { peer, since });
        }
    }

    fn disconnect(&mut self, now: Time, port: u32) {
        for end in [self.peer(port), Some(port)].into_iter().flatten() {
            if let Some(end) = self.ports.get_mut(end as usize)
                && let Some(circuit) = end.circuit.take()
                && circuit.since < now
            {
                end.was = Some((circuit, now));
            }
        }
    }

    /// where a packet of `bytes` goes whose last bit comes in at `port` now
    fn through(&self, now: Time, port: u32, bytes: u32) -> Option<u32> {
        let port = self.ports.get(port as usize)?;
        let took = (port.fiber.speed).time((port.fiber.preamble + bytes).into());
        let began = Time::from_ps(now.as_ps().checked_sub(took.as_ps())?);
        match (port.circuit, port.was) {
            (Some(circuit), _) if began >= circuit.since => Some(circuit.peer),
            (_, Some((circuit, until))) if began >= circuit.since && now <= until => {
                Some(circuit.peer)
            }
            _ => None,
        }
    }

    pub(super) fn handle<H, W, S, R>(
        &mut self,
        now: Time,
        from: Source,
        event: Event<H, W, S>,
        out: &mut Outbox<Event<H, W, S>, Record<R>>,
    ) {
        match (event, from) {
            (Event::Reconfigure { port, peer }, _) => self.reconfigure(now, port, peer),
            (Event::Packet(packet), Source::Edge(Incoming(port))) => {
                match self.through(now, port, packet.bytes) {
                    Some(to) => {
                        self.counters.packets += 1;
                        let delay = self.ports[to as usize].fiber.delay;
                        out.send(Outgoing(to), delay, Event::Packet(packet));
                    }
                    None => {
                        self.counters.lost += 1;
                        out.record(|| Record::Lost {
                            dst: packet.dst,
                            src: packet.src,
                            bytes: packet.bytes,
                        });
                    }
                }
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 800 Gb/s: a packet of 1,000 bytes after 8 of preamble is 10,080 ps on the link
    const FIBER: Fiber = Fiber {
        speed: Speed::gbps(800),
        preamble: 8,
        delay: Duration::from_ns(10),
        lock: Duration::ZERO,
    };
    const PACKET: u64 = 10_080;

    fn at(ps: u64) -> Time {
        Time::from_ps(ps)
    }

    /// a circuit made at 1 us with 1 us of dark and 1 us of lock is lit from 3 us. a packet
    /// passes if its first bit is at the switch from then on
    #[test]
    fn a_frame_passes_if_it_begins_once_the_circuit_is_lit() {
        let locks = Fiber {
            lock: Duration::from_us(1),
            ..FIBER
        };
        let mut ocs = Ocs::new(Duration::from_us(1), vec![locks; 2]);
        ocs.reconfigure(at(1_000_000), 0, Some(1));
        assert_eq!(ocs.through(at(3_000_000 + PACKET - 1), 0, 1_000), None);
        assert_eq!(ocs.through(at(3_000_000 + PACKET), 0, 1_000), Some(1));
        assert_eq!(ocs.through(at(3_000_000 + PACKET), 1, 1_000), Some(0));
    }

    /// a circuit ends at 5 us. a packet whose last bit is at the switch by then has crossed
    #[test]
    fn a_frame_passes_if_it_ends_before_its_circuit_does() {
        let mut ocs = Ocs::new(Duration::ZERO, vec![FIBER; 3]).connected(0, 1);
        ocs.reconfigure(at(5_000_000), 0, Some(2));
        assert_eq!(ocs.through(at(5_000_000), 0, 1_000), Some(1));
        assert_eq!(ocs.through(at(5_000_000), 1, 1_000), Some(0));
        assert_eq!(ocs.through(at(5_000_001), 0, 1_000), None);
        assert_eq!(ocs.through(at(5_000_000 + PACKET), 0, 1_000), Some(2));
        // the port that was left has no circuit, and one that never had one loses all
        assert_eq!(ocs.through(at(6_000_000), 1, 1_000), None);
        assert_eq!((ocs.peer(1), ocs.peer(2)), (None, Some(0)));
    }

    /// circuits made and ended in one moment, or ended while still dark, carried nothing:
    /// a packet that ends as its own circuit does still passes on it
    #[test]
    fn a_circuit_that_was_never_lit_hides_none_before_it() {
        let mut ocs = Ocs::new(Duration::from_us(1), vec![FIBER; 4]).connected(0, 1);
        ocs.reconfigure(at(5_000_000), 0, Some(2));
        ocs.reconfigure(at(5_000_000), 0, Some(3));
        ocs.reconfigure(at(5_000_000), 3, None);
        assert_eq!(ocs.through(at(5_000_000), 0, 1_000), Some(1));
        ocs.reconfigure(at(5_000_000), 0, Some(2));
        ocs.reconfigure(at(5_500_000), 0, Some(3));
        assert_eq!(ocs.through(at(5_500_000), 0, 1_000), None);
        assert_eq!(ocs.through(at(6_500_000 + PACKET), 0, 1_000), Some(3));
    }

    /// a circuit told to be what it is stays lit, said from either port
    #[test]
    fn joining_what_is_joined_changes_nothing() {
        let mut ocs = Ocs::new(Duration::from_us(1), vec![FIBER; 2]).connected(0, 1);
        ocs.reconfigure(at(5_000_000), 0, Some(1));
        ocs.reconfigure(at(5_000_000), 1, Some(0));
        assert_eq!(ocs.through(at(5_000_000 + PACKET), 0, 1_000), Some(1));
        assert_eq!(ocs.through(at(5_000_000 + PACKET), 1, 1_000), Some(0));
    }
}
