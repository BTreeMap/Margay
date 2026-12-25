//! an optical circuit switch: light in at a port leaves at its partner, or is lost.
//! simplified: a packet is heard at its last bit, so nothing behind the switch cuts through

use super::{Event, Record};
use crate::kernel::{Duration, Incoming, Outbox, Outgoing, Source, Time};

/// one port of an optical circuit switch
#[derive(Clone, Copy, Debug)]
pub struct Fiber {
    /// time of a byte on the line in
    pub byte: Duration,
    /// bytes before each packet on the line in
    pub preamble: u32,
    /// from this port to the queue at its far end
    pub reach: Duration,
    /// what the receiver at its far end needs once light returns
    pub lock: Duration,
}

/// a circuit, seen from one of its two ports
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
struct Circuit {
    to: u32,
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
pub struct Passed {
    /// packets that crossed
    pub packets: u64,
    /// packets that met no circuit, or a dark one
    pub lost: u64,
}

/// an optical circuit switch
#[derive(Clone, Debug)]
pub struct Ocs {
    /// time a circuit is dark when it is made
    moves: Duration,
    ports: Vec<Port>,
    passed: Passed,
}

impl Ocs {
    /// a switch with these ports, none joined
    pub fn new(moves: Duration, fibers: Vec<Fiber>) -> Ocs {
        let port = |fiber| Port {
            fiber,
            circuit: None,
            was: None,
        };
        Ocs {
            moves,
            ports: fibers.into_iter().map(port).collect(),
            passed: Passed::default(),
        }
    }

    /// the port `port` is joined to
    pub fn partner(&self, port: u32) -> Option<u32> {
        Some(self.ports.get(port as usize)?.circuit?.to)
    }

    /// what it has done so far
    pub fn passed(&self) -> Passed {
        self.passed
    }

    /// the same switch with `a` and `b` joined before the run: lit, and locked
    pub(super) fn joined(mut self, a: u32, b: u32) -> Ocs {
        self.join(Time::ZERO, (a, b), None);
        self
    }

    fn change(&mut self, now: Time, port: u32, to: Option<u32>) {
        match to {
            Some(to) => self.join(now, (port, to), Some(now + self.moves)),
            None => self.part(now, port),
        }
    }

    /// each of `a` and `b` leaves the partner it had. light returns at `lit`. joined
    /// already, they stay as they are
    fn join(&mut self, now: Time, (a, b): (u32, u32), lit: Option<Time>) {
        if a == b || a.max(b) as usize >= self.ports.len() || self.partner(a) == Some(b) {
            return;
        }
        for (port, to) in [(a, b), (b, a)] {
            self.part(now, port);
            let lock = self.ports[to as usize].fiber.lock;
            let since = lit.map_or(Time::ZERO, |lit| lit + lock);
            self.ports[port as usize].circuit = Some(Circuit { to, since });
        }
    }

    fn part(&mut self, now: Time, port: u32) {
        for end in [self.partner(port), Some(port)].into_iter().flatten() {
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
        let took = port.fiber.byte * u64::from(port.fiber.preamble + bytes);
        let began = Time::from_ps(now.as_ps().checked_sub(took.as_ps())?);
        match (port.circuit, port.was) {
            (Some(circuit), _) if began >= circuit.since => Some(circuit.to),
            (_, Some((circuit, until))) if began >= circuit.since && now <= until => {
                Some(circuit.to)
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
            (Event::Reconfigure { port, peer }, _) => self.change(now, port, peer),
            (Event::Packet(packet), Source::Edge(Incoming(port))) => {
                match self.through(now, port, packet.bytes) {
                    Some(to) => {
                        self.passed.packets += 1;
                        let reach = self.ports[to as usize].fiber.reach;
                        out.send(Outgoing(to), reach, Event::Packet(packet));
                    }
                    None => {
                        self.passed.lost += 1;
                        out.record(|| Record::Lost {
                            to: packet.to,
                            from: packet.from,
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

    /// 800 Gb/s: a packet of 1,000 bytes after 8 of preamble is 10,080 ps on the line
    const FIBER: Fiber = Fiber {
        byte: Duration::from_ps(10),
        preamble: 8,
        reach: Duration::from_ns(10),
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
        ocs.change(at(1_000_000), 0, Some(1));
        assert_eq!(ocs.through(at(3_000_000 + PACKET - 1), 0, 1_000), None);
        assert_eq!(ocs.through(at(3_000_000 + PACKET), 0, 1_000), Some(1));
        assert_eq!(ocs.through(at(3_000_000 + PACKET), 1, 1_000), Some(0));
    }

    /// a circuit ends at 5 us. a packet whose last bit is at the switch by then has crossed
    #[test]
    fn a_frame_passes_if_it_ends_before_its_circuit_does() {
        let mut ocs = Ocs::new(Duration::ZERO, vec![FIBER; 3]).joined(0, 1);
        ocs.change(at(5_000_000), 0, Some(2));
        assert_eq!(ocs.through(at(5_000_000), 0, 1_000), Some(1));
        assert_eq!(ocs.through(at(5_000_000), 1, 1_000), Some(0));
        assert_eq!(ocs.through(at(5_000_001), 0, 1_000), None);
        assert_eq!(ocs.through(at(5_000_000 + PACKET), 0, 1_000), Some(2));
        // the port that was left has no circuit, and one that never had one loses all
        assert_eq!(ocs.through(at(6_000_000), 1, 1_000), None);
        assert_eq!((ocs.partner(1), ocs.partner(2)), (None, Some(0)));
    }

    /// circuits made and ended in one moment, or ended while still dark, carried nothing:
    /// a packet that ends as its own circuit does still passes on it
    #[test]
    fn a_circuit_that_was_never_lit_hides_none_before_it() {
        let mut ocs = Ocs::new(Duration::from_us(1), vec![FIBER; 4]).joined(0, 1);
        ocs.change(at(5_000_000), 0, Some(2));
        ocs.change(at(5_000_000), 0, Some(3));
        ocs.change(at(5_000_000), 3, None);
        assert_eq!(ocs.through(at(5_000_000), 0, 1_000), Some(1));
        ocs.change(at(5_000_000), 0, Some(2));
        ocs.change(at(5_500_000), 0, Some(3));
        assert_eq!(ocs.through(at(5_500_000), 0, 1_000), None);
        assert_eq!(ocs.through(at(6_500_000 + PACKET), 0, 1_000), Some(3));
    }

    /// a circuit told to be what it is stays lit, said from either port
    #[test]
    fn joining_what_is_joined_changes_nothing() {
        let mut ocs = Ocs::new(Duration::from_us(1), vec![FIBER; 2]).joined(0, 1);
        ocs.change(at(5_000_000), 0, Some(1));
        ocs.change(at(5_000_000), 1, Some(0));
        assert_eq!(ocs.through(at(5_000_000 + PACKET), 0, 1_000), Some(1));
        assert_eq!(ocs.through(at(5_000_000 + PACKET), 1, 1_000), Some(0));
    }
}
