//! an optical circuit switch: light in at a port leaves at its peer, or is lost.
//! simplified: a packet is acted on at its last bit, so nothing behind the switch cuts through

use super::packet::Frame;
use super::port::{Speed, WhileDown};
use super::{Loss, Wire};
use crate::kernel::{Duration, OutEdge, Time};

#[derive(Clone, Copy, Debug)]
pub struct Fiber {
    pub speed: Speed,
    pub preamble: u32,
    /// from this port to the queue at its far end: propagation, and `latency` of the
    /// switch there
    pub delay: Duration,
    pub latency: Duration,
    /// lock time of the receiver at its far end, once light returns
    pub lock: Duration,
}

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

#[derive(Clone, Copy, PartialEq, Eq, Default, Debug)]
pub struct OcsCounters {
    pub packets: u64,
    /// packets that met no circuit, or one not yet lit
    pub no_circuit: u64,
}

#[derive(Clone, Debug)]
pub struct Ocs {
    reconfiguration: Duration,
    ports: Vec<Port>,
    rotation: Option<RotorSchedule>,
    /// whether the far ends detect loss of signal, and what their ports do then
    loss_of_signal: Option<WhileDown>,
    counters: OcsCounters,
}

/// matchings that a circuit switch goes through in turn, whatever the traffic, as the rotor
/// switches of RotorNet and Opera
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct RotorSchedule {
    /// when the first matching gives way to the second
    pub first: Time,
    /// from one matching to the next, the reconfiguration within it
    pub slot: Duration,
    /// each the peer of every port. the last gives way to the first
    pub matchings: Vec<Vec<Option<u32>>>,
}

impl RotorSchedule {
    /// which matching holds at `time`, and since when, or `first` less one slot
    pub(super) fn at(&self, time: Time) -> (usize, Duration) {
        let (time, first, slot) = (time.as_ps(), self.first.as_ps(), self.slot.as_ps());
        // the first matching has held for a slot when it gives way
        let since = u128::from(time) + u128::from(slot) - u128::from(first);
        let slots = (since / u128::from(slot)) as usize;
        let within = (since % u128::from(slot)) as u64;
        (slots % self.matchings.len(), Duration::from_ps(within))
    }
}

impl Ocs {
    /// no port connected
    pub fn new(reconfiguration: Duration, fibers: Vec<Fiber>) -> Ocs {
        let port = |fiber| Port {
            fiber,
            circuit: None,
            was: None,
        };
        Ocs {
            reconfiguration,
            ports: fibers.into_iter().map(port).collect(),
            rotation: None,
            loss_of_signal: None,
            counters: OcsCounters::default(),
        }
    }

    pub fn peer(&self, port: u32) -> Option<u32> {
        Some(self.ports.get(port as usize)?.circuit?.peer)
    }

    pub fn counters(&self) -> OcsCounters {
        self.counters
    }

    /// the same switch with `a` and `b` connected before the run: lit, and locked
    pub(super) fn connected(mut self, a: u32, b: u32) -> Ocs {
        self.connect(Time::ZERO, (a, b), None);
        self
    }

    /// the same switch, whose far ends detect loss of signal
    pub(super) fn detected(mut self, packets: Option<WhileDown>) -> Ocs {
        self.loss_of_signal = packets;
        self
    }

    /// the same switch, to be told once to `rotate`
    pub(super) fn rotating(mut self, rotation: Option<RotorSchedule>) -> Ocs {
        self.rotation = rotation;
        self
    }

    /// goes on to the next matching. how long until the one after
    pub(super) fn rotate<P>(&mut self, now: Time, out: &mut impl Wire<P>) -> Option<Duration> {
        let rotation = self.rotation.take()?;
        let (at, _) = rotation.at(now);
        let matching = (0..).zip(&rotation.matchings[at]);
        // one of the two ends says it
        let once = matching.filter(|(port, peer)| peer.is_none_or(|peer| *port < peer));
        self.reconfigure(now, once.map(|(port, peer)| (port, *peer)), out);
        let slot = rotation.slot;
        self.rotation = Some(rotation);
        Some(slot)
    }

    /// connects each port to its peer, or to nothing
    pub(super) fn reconfigure<P>(
        &mut self,
        now: Time,
        connections: impl IntoIterator<Item = (u32, Option<u32>)>,
        out: &mut impl Wire<P>,
    ) {
        let circuits =
            |ocs: &Ocs| -> Vec<_> { ocs.ports.iter().map(|port| port.circuit).collect() };
        let before = self.loss_of_signal.map(|_| circuits(self));
        let lit = now + self.reconfiguration;
        for (port, peer) in connections {
            match peer {
                Some(peer) => self.connect(now, (port, peer), Some(lit)),
                None => self.disconnect(now, port),
            }
        }
        if let (Some(packets), Some(before)) = (self.loss_of_signal, before) {
            self.show(lit, packets, &before, out);
        }
    }

    /// tells the far end of each port whose circuit is not that of `before`
    fn show<P>(
        &self,
        lit: Time,
        packets: WhileDown,
        before: &[Option<Circuit>],
        out: &mut impl Wire<P>,
    ) {
        for (number, (port, before)) in (0..).zip(self.ports.iter().zip(before)) {
            if port.circuit == *before {
                continue;
            }
            let Fiber {
                delay,
                latency,
                lock,
                ..
            } = port.fiber;
            // the link is up again once both receivers have locked
            let locked = |peer: u32| lock.max(self.ports[peer as usize].fiber.lock);
            let until = (port.circuit).map(|to| lit + (delay - latency) + locked(to.peer));
            let until = until.unwrap_or(Time::MAX);
            out.send(
                OutEdge(number),
                delay,
                Frame::LossOfSignal { until, packets },
            );
        }
    }

    /// each of `a` and `b` leaves the peer it had. light returns at `lit`. connected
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

    /// a frame whose last bit comes in at `port` now
    pub(super) fn pass<P>(
        &mut self,
        now: Time,
        port: u32,
        frame: Frame<P>,
        out: &mut impl Wire<P>,
    ) {
        if let Frame::Connect(connections) = frame {
            return self.reconfigure(now, connections.iter().copied(), out);
        }
        match (self.through(now, port, frame.bytes()), frame) {
            (Some(to), frame) => {
                self.counters.packets += 1;
                let delay = self.ports[to as usize].fiber.delay;
                out.send(OutEdge(to), delay, frame);
            }
            (None, Frame::Packet(packet)) => {
                self.counters.no_circuit += 1;
                out.lost(|| Loss::NoCircuit {
                    dst: packet.dst,
                    src: packet.src,
                    bytes: packet.bytes,
                });
            }
            (None, _) => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::CreditUpdate;

    /// 800 Gb/s: a packet of 1,000 bytes after 8 of preamble is 10,080 ps on the link
    const FIBER: Fiber = Fiber {
        speed: Speed::gbps(800),
        preamble: 8,
        delay: Duration::from_ns(10),
        latency: Duration::ZERO,
        lock: Duration::ZERO,
    };
    const PACKET: u64 = 10_080;

    fn at(ps: u64) -> Time {
        Time::from_ps(ps)
    }

    /// port, delay in ns and `until` in ns of every `LossOfSignal`
    #[derive(Default)]
    struct Log(Vec<(u32, u64, u64)>);

    impl Wire<()> for Log {
        fn send(&mut self, edge: OutEdge, delay: Duration, frame: Frame<()>) {
            let Frame::LossOfSignal { until, .. } = frame else {
                panic!("{frame:?}");
            };
            let delay = delay.as_ps() / 1_000;
            self.0.push((edge.0, delay, until.as_ps() / 1_000));
        }

        fn tx_done(&mut self, _: Duration, _: u32) {}
        fn credit_update(&mut self, _: Duration, _: u32, _: CreditUpdate) {
            unreachable!("no credits here");
        }

        fn lost(&mut self, _: impl Fn() -> Loss) {}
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
        ocs.reconfigure(at(1_000_000), [(0, Some(1))], &mut Log::default());
        assert_eq!(ocs.through(at(3_000_000 + PACKET - 1), 0, 1_000), None);
        assert_eq!(ocs.through(at(3_000_000 + PACKET), 0, 1_000), Some(1));
        assert_eq!(ocs.through(at(3_000_000 + PACKET), 1, 1_000), Some(0));
    }

    /// a circuit ends at 5 us. a packet whose last bit is at the switch by then has crossed
    #[test]
    fn a_frame_passes_if_it_ends_before_its_circuit_does() {
        let mut ocs = Ocs::new(Duration::ZERO, vec![FIBER; 3]).connected(0, 1);
        ocs.reconfigure(at(5_000_000), [(0, Some(2))], &mut Log::default());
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
        ocs.reconfigure(at(5_000_000), [(0, Some(2))], &mut Log::default());
        ocs.reconfigure(at(5_000_000), [(0, Some(3))], &mut Log::default());
        ocs.reconfigure(at(5_000_000), [(3, None)], &mut Log::default());
        assert_eq!(ocs.through(at(5_000_000), 0, 1_000), Some(1));
        ocs.reconfigure(at(5_000_000), [(0, Some(2))], &mut Log::default());
        ocs.reconfigure(at(5_500_000), [(0, Some(3))], &mut Log::default());
        assert_eq!(ocs.through(at(5_500_000), 0, 1_000), None);
        assert_eq!(ocs.through(at(6_500_000 + PACKET), 0, 1_000), Some(3));
    }

    /// a circuit told to be what it is stays lit, said from either port
    #[test]
    fn joining_what_is_joined_changes_nothing() {
        let mut ocs = Ocs::new(Duration::from_us(1), vec![FIBER; 2]).connected(0, 1);
        ocs.reconfigure(at(5_000_000), [(0, Some(1))], &mut Log::default());
        ocs.reconfigure(at(5_000_000), [(1, Some(0))], &mut Log::default());
        assert_eq!(ocs.through(at(5_000_000 + PACKET), 0, 1_000), Some(1));
        assert_eq!(ocs.through(at(5_000_000 + PACKET), 1, 1_000), Some(0));
    }

    /// 0 and 1 were connected, as were 2 and 3. at 5 us 0 goes to 2, dark for 1 us. the
    /// receiver of 2 locks in 500 ns, that of 0 in none, and both ends wait for it. 1 and 3
    /// are left without. what stays as it is says nothing
    #[test]
    fn the_far_ends_see_their_light_go() {
        let slow = Fiber {
            lock: Duration::from_ns(500),
            delay: Duration::from_ns(270),
            latency: Duration::from_ns(250),
            ..FIBER
        };
        let ocs = Ocs::new(Duration::from_us(1), vec![FIBER, FIBER, slow, FIBER, FIBER]);
        let mut ocs = ocs.connected(0, 1).connected(2, 3);
        let mut log = Log::default();
        ocs.reconfigure(at(4_000_000), [(4, None)], &mut log);
        ocs = ocs.detected(Some(WhileDown::Hold));
        ocs.reconfigure(at(4_000_000), [(1, Some(0))], &mut log);
        assert_eq!(log.0, []);
        ocs.reconfigure(at(5_000_000), [(0, Some(2))], &mut log);
        let gone = Time::MAX.as_ps() / 1_000;
        let lost = [(1, 10, gone), (3, 10, gone)];
        let lit = [(0, 10, 6_510), (2, 270, 6_520)];
        assert_eq!(log.0, [lit[0], lost[0], lit[1], lost[1]]);
    }
}
