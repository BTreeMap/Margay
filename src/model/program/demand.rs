//! circuits that follow demand, as in Helios (Farrington et al.) and c-Through (Wang et al.),
//! both SIGCOMM 2010. a rack keeps apart what it holds for each other rack and reports it. a
//! controller gives the circuits of an optical circuit switch to pairs of racks: it tells
//! the racks to stop, then the circuit switch to move, and a rack sends again when it sees
//! light. what has no circuit goes over the packet switches, if there are any.
//! simplified: one circuit switch, with one fiber to each rack

use super::{Asic, PacketOf, Program};
use crate::kernel::Duration;
use crate::model::host::Hears;
use crate::model::packet::{Carried, Connections, Packet, Payload};
use crate::model::roce::control::RateControl;
use crate::model::tcp::CongestionControl;
use std::collections::VecDeque;
use std::hash::Hash;
use std::sync::Arc;

/// where the switch of a rack attaches. ports are its own unless it says otherwise
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Rack {
    pub switch: u32,
    /// to the controller, and the controller's port to it
    pub control: (u32, u32),
    /// to the circuit switch, and the port there
    pub fiber: (u32, u32),
    /// to the packet switches
    pub uplink: Option<u32>,
}

/// from bytes held, by rack and then by the rack they are for, and the circuits there are:
/// the circuits to have, by rack
pub type Choose = fn(&[Arc<[u64]>], &[Option<u32>]) -> Vec<Option<u32>>;

#[derive(Clone, Debug)]
pub struct Plan {
    /// the controller: a switch without hosts, and its port to the circuit switch
    pub controller: (u32, u32),
    pub racks: Vec<Rack>,
    /// between two reports of a rack, and between two decisions
    pub period: Duration,
    /// from a decision to the command: long enough for the racks to have stopped, and for
    /// what they sent before to be across
    pub drain: Duration,
    /// bytes a rack holds for each other rack. what finds no room is dropped
    pub room: u64,
    /// traffic class of reports and of what the controller says
    pub class: u8,
    pub choose: Choose,
}

/// a program for the racks, the controller and the packet switches between racks. a rack or
/// the controller begins its first period when it is told `Start`
#[derive(Clone)]
pub struct Demand<H> {
    plan: Arc<Plan>,
    /// which rack a switch is, by its number
    racks: Arc<[Option<u32>]>,
    role: Role<H>,
}

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct Start;

#[derive(Clone, PartialEq, Eq, Hash, Debug)]
pub enum Message {
    /// from a rack: bytes it holds, by the rack they are for
    Held(Arc<[u64]>),
    /// to a rack: stop. when light is back its circuit leads there
    Circuit(Option<u32>),
}

#[derive(Clone, PartialEq, Eq, Hash, Debug)]
pub enum Timer {
    Period,
    Connect(Connections),
}

/// the circuits the controller has decided on, by rack, where they are not those it had
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Decided(pub Vec<Option<u32>>);

type Held<H> = Packet<Payload<Carried<H, ()>, Message>>;

#[derive(Clone)]
enum Role<H> {
    /// a packet switch, or not yet told to start
    Forward,
    Rack(Holding<H>),
    Controller {
        held: Vec<Arc<[u64]>>,
        circuits: Vec<Option<u32>>,
    },
}

#[derive(Clone)]
struct Holding<H> {
    rack: Rack,
    /// packets and bytes, by the rack they are for
    queues: Vec<(VecDeque<Held<H>>, u64)>,
    /// where the circuit leads, unless it is about to move
    circuit: Option<u32>,
    /// where it will lead once light is back, if the controller has said so
    next: Option<Option<u32>>,
    /// light went before the controller said so
    ahead: bool,
    /// a call of `port_idle` is to come: for the fiber, and for the uplink
    busy: [bool; 2],
    /// whose packets the uplink takes next
    turn: usize,
}

impl<H> Demand<H> {
    pub fn new(plan: Plan) -> Demand<H> {
        let switches = plan.racks.iter().map(|rack| rack.switch + 1).max();
        let mut racks = vec![None; switches.unwrap_or(0) as usize];
        for (at, rack) in (0..).zip(&plan.racks) {
            racks[rack.switch as usize] = Some(at);
        }
        Demand {
            plan: Arc::new(plan),
            racks: racks.into(),
            role: Role::Forward,
        }
    }

    /// bytes this rack holds, by the rack they are for
    pub fn held(&self) -> Option<Vec<u64>> {
        match &self.role {
            Role::Rack(holding) => Some(holding.queues.iter().map(|(_, bytes)| *bytes).collect()),
            _ => None,
        }
    }
}

/// pairs of racks in order of what the two hold for each other. a circuit nobody else asks
/// for stays, and between equals the one there is does
pub fn greedy(held: &[Arc<[u64]>], circuits: &[Option<u32>]) -> Vec<Option<u32>> {
    let racks = held.len();
    let mut pairs = Vec::new();
    for (a, theirs) in held.iter().enumerate() {
        for b in a + 1..racks {
            let there = circuits[a] == Some(b as u32);
            let bytes = theirs[b] + held[b][a];
            if bytes > 0 || there {
                pairs.push((std::cmp::Reverse((bytes, there)), a, b));
            }
        }
    }
    pairs.sort_unstable();
    let mut chosen = vec![None; racks];
    for (_, a, b) in pairs {
        if chosen[a].is_none() && chosen[b].is_none() {
            (chosen[a], chosen[b]) = (Some(b as u32), Some(a as u32));
        }
    }
    chosen
}

impl<H: Clone> Holding<H> {
    fn new(rack: Rack, racks: usize) -> Holding<H> {
        Holding {
            rack,
            queues: vec![(VecDeque::new(), 0); racks],
            circuit: None,
            next: None,
            ahead: false,
            busy: [false; 2],
            turn: 0,
        }
    }

    /// gives back what finds no room
    fn hold(&mut self, to: usize, packet: Held<H>, room: u64) -> Option<Held<H>> {
        let (queue, bytes) = &mut self.queues[to];
        let after = *bytes + u64::from(packet.bytes);
        if after > room {
            return Some(packet);
        }
        *bytes = after;
        queue.push_back(packet);
        None
    }

    /// the next packet for the fiber, or for the uplink: that of the next rack in turn
    /// without a circuit that is `lit`
    fn next(&mut self, uplink: bool, lit: bool) -> Option<Held<H>> {
        let racks = self.queues.len();
        let circuit = self.circuit.filter(|_| lit).map(|to| to as usize);
        let to = if uplink {
            let turn = (0..racks).map(|n| (self.turn + n) % racks);
            let mut ready = turn.filter(|to| Some(*to) != circuit);
            let to = ready.find(|to| !self.queues[*to].0.is_empty())?;
            self.turn = to + 1;
            to
        } else {
            circuit?
        };
        let (queue, bytes) = &mut self.queues[to];
        let packet = queue.pop_front()?;
        *bytes -= u64::from(packet.bytes);
        Some(packet)
    }

    /// one packet at a time for each port, so that what waits can still go another way
    fn serve<X: Asic<H, Demand<H>>>(&mut self, asic: &mut X)
    where
        Demand<H>: Program<H, Shim = (), Message = Message>,
    {
        let fiber = self.rack.fiber.0;
        let lit = asic.ports()[fiber as usize].is_up(asic.now());
        for (lane, port) in [Some(fiber), self.rack.uplink].iter().enumerate() {
            if let (Some(port), false) = (*port, self.busy[lane])
                && let Some(packet) = self.next(lane == 1, lit)
            {
                self.busy[lane] = true;
                asic.send(port, packet);
                asic.notify_idle(port);
            }
        }
    }

    /// the circuit leads somewhere else. it may be dark until later
    fn moved<X: Asic<H, Demand<H>>>(&mut self, to: Option<u32>, asic: &mut X)
    where
        Demand<H>: Program<H, Shim = (), Message = Message>,
    {
        self.circuit = to;
        let port = self.rack.fiber.0;
        if !self.busy[0] && !asic.ports()[port as usize].is_up(asic.now()) {
            self.busy[0] = true;
            asic.notify_idle(port);
        }
        self.serve(asic);
    }
}

impl<H: Clone + Hash> Program<H> for Demand<H> {
    type Shim = ();
    type Message = Message;
    type Timer = Timer;
    type Input = Start;
    type Record = Decided;
    type Egress = ();

    fn input<X: Asic<H, Self>>(&mut self, _: Start, asic: &mut X) {
        let (plan, racks) = (&self.plan, self.plan.racks.len());
        let own = self.racks.get(asic.number() as usize).copied().flatten();
        self.role = match own {
            Some(at) => Role::Rack(Holding::new(plan.racks[at as usize], racks)),
            None => Role::Controller {
                held: vec![vec![0; racks].into(); racks],
                circuits: vec![None; racks],
            },
        };
        asic.timer(plan.period, Timer::Period);
    }

    fn packet<X: Asic<H, Self>>(&mut self, _: u32, packet: PacketOf<H, Self>, asic: &mut X) {
        let to = packet.dst.switch;
        match &mut self.role {
            Role::Rack(holding) if to != asic.number() => match self.racks.get(to as usize) {
                Some(Some(to)) => {
                    if let Some(packet) = holding.hold(*to as usize, packet, self.plan.room) {
                        return asic.drop(packet);
                    }
                    holding.serve(asic);
                }
                _ => asic.unroutable(packet),
            },
            _ => asic.forward(packet),
        }
    }

    fn message<X: Asic<H, Self>>(&mut self, from: u32, message: Message, asic: &mut X) {
        match (&mut self.role, message) {
            (Role::Controller { held, .. }, Message::Held(bytes)) => {
                let racks = self.plan.racks.iter();
                for (rack, held) in racks.zip(held) {
                    if rack.control.1 == from {
                        *held = bytes.clone();
                    }
                }
            }
            (Role::Rack(holding), Message::Circuit(to)) if holding.ahead => {
                holding.ahead = false;
                holding.moved(to, asic);
            }
            (Role::Rack(holding), Message::Circuit(to)) => {
                (holding.circuit, holding.next) = (None, Some(to));
            }
            _ => {}
        }
    }

    fn timer<X: Asic<H, Self>>(&mut self, timer: Timer, asic: &mut X) {
        let plan = &self.plan;
        match (&mut self.role, timer) {
            (Role::Rack(holding), Timer::Period) => {
                let held: Arc<[u64]> = holding.queues.iter().map(|(_, bytes)| *bytes).collect();
                let bytes = 64 + 8 * held.len() as u32;
                asic.tell(
                    holding.rack.control.0,
                    plan.class,
                    bytes,
                    Message::Held(held),
                );
                asic.timer(plan.period, Timer::Period);
            }
            (Role::Controller { held, circuits }, Timer::Period) => {
                asic.timer(plan.period, Timer::Period);
                let chosen = (plan.choose)(held, circuits);
                let mut connect = Vec::new();
                for (at, rack) in plan.racks.iter().enumerate() {
                    if chosen[at] == circuits[at] {
                        continue;
                    }
                    asic.tell(rack.control.1, plan.class, 64, Message::Circuit(chosen[at]));
                    // one of the two ends says it
                    if chosen[at].is_none_or(|peer| at < peer as usize) {
                        let peer = chosen[at].map(|peer| plan.racks[peer as usize].fiber.1);
                        connect.push((rack.fiber.1, peer));
                    }
                }
                if connect.is_empty() {
                    return;
                }
                circuits.clone_from(&chosen);
                asic.record(|| Decided(chosen.clone()));
                // a timer is 1 ps ahead at least
                let drain = plan.drain.max(Duration::from_ps(1));
                asic.timer(drain, Timer::Connect(connect.into()));
            }
            (Role::Controller { .. }, Timer::Connect(connections)) => {
                asic.connect(plan.controller.1, connections);
            }
            _ => {}
        }
    }

    fn port_idle<X: Asic<H, Self>>(&mut self, port: u32, asic: &mut X) {
        if let Role::Rack(holding) = &mut self.role {
            holding.busy[usize::from(port != holding.rack.fiber.0)] = false;
            holding.serve(asic);
        }
    }

    fn link_changed<X: Asic<H, Self>>(&mut self, port: u32, asic: &mut X) {
        if let Role::Rack(holding) = &mut self.role
            && port == holding.rack.fiber.0
        {
            let next = holding.next.take();
            holding.ahead = next.is_none();
            holding.moved(next.flatten(), asic);
        }
    }
}

// hosts hear nothing of it
impl Hears<Message> for crate::model::Ndp {}
impl Hears<Message> for crate::model::OpenLoop {}
impl<C: RateControl> Hears<Message> for crate::model::Roce<C> {}
impl<C: CongestionControl> Hears<Message> for crate::model::tcp::Tcp<C> {}
impl Hears<Message> for crate::model::Uet {}
