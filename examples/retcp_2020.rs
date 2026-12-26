//! TCP over a packet network and, for 180 us in every 4.8 ms, over a circuit eight times as
//! fast (Mukerjee et al., Adapting TCP for Reconfigurable Datacenter Networks, NSDI 2020):
//!   cargo run --release --example retcp_2020 [-- congestion small large ahead weeks]
//! 16 hosts of a rack send to 16 of another. the switch of a rack holds `small` packets for
//! the other rack, and `large` from `ahead` us before the circuit until it goes. `congestion`
//! is cubic, reno, dctcp, vegas, bbr or retcp. prints the share of the circuit in use, and the
//! median and the 99th percentile of the time packets take from switch to switch, in us.
//! both ideas of the paper are written here, against the interfaces of the library: a switch
//! that makes room ahead of a circuit, and a window that follows it

use margay::kernel::{Duration, Parallel, Time};
use margay::model::presets::retcp_2020::{
    CIRCUIT, CIRCUIT_DELAY, DAY, HOST, HOSTS_PER_RACK, LARGE, MARKS, NIGHT, PACKET, PACKET_DELAY,
    RACKS, SMALL, TCP,
};
use margay::model::presets::{bbr_2016, linux_6_18, ns_3_49, rfc_9438};
use margay::model::program::{Asic, PacketOf, Program};
use margay::model::tcp::{Ack, Algorithm, Cause, Config, CongestionControl, Segment, Tcp, Window};
use margay::model::{Ecn, Flow, HostId, Link, LossModel, Network, Queue, RotorSchedule, Speed};
use std::collections::VecDeque;
use std::convert::Infallible;
use std::error::Error;

const SLOT: u64 = DAY.as_ps() + NIGHT.as_ps();
/// slots of a week
const SLOTS: u64 = RACKS - 1;
/// from a rack to the circuit switch. the rest of the way comes after it, so that a circuit
/// that goes loses nothing
const NEAR: Duration = Duration::from_ns(1);

// ports of a rack's switch, before those of its hosts
const UPLINK: u32 = 0;
const OUT: u32 = 1;
const BACK: u32 = 2;

/// what one end of the two needs to know of the week
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
struct Week {
    /// first and last slot with a circuit to the other rack
    days: (u64, u64),
    /// packets there is room for, and from how many they are marked: away from the circuit,
    /// and from `ahead` before it until it goes
    room: [(usize, usize); 2],
    ahead: Duration,
    /// ACKs have ECE while the rack is `ready`
    echo: bool,
}

impl Week {
    /// the port to the other rack, and until when. in the night before a circuit, none
    fn way(&self, now: Time) -> Option<(u32, Time)> {
        let (slot, within) = (now.as_ps() / SLOT % SLOTS, now.as_ps() % SLOT);
        let end = Time::from_ps(now.as_ps() - within + SLOT);
        match (self.days.0..=self.days.1).contains(&slot) {
            true => (within >= NIGHT.as_ps()).then_some((OUT, end)),
            // the packet network stays
            false => Some((UPLINK, Time::MAX)),
        }
    }

    /// whether there is a circuit, or will be within `ahead`
    fn ready(&self, now: Time) -> bool {
        let within = now.as_ps() % (SLOTS * SLOT);
        let from = self.days.0 * SLOT + NIGHT.as_ps() - self.ahead.as_ps();
        (from..(self.days.1 + 1) * SLOT).contains(&within)
    }
}

/// the switch of a rack, once it is told its week. other switches forward
#[derive(Clone)]
struct Tor {
    week: Option<Week>,
    queue: VecDeque<PacketOf<Segment, Tor>>,
    /// a call of `port_idle` is to come: for `UPLINK`, and for `OUT`
    busy: [bool; 2],
    /// ns that segments took to come here from the switch of their rack
    delays: Vec<u32>,
}

impl Tor {
    fn serve<X: Asic<Segment, Tor>>(&mut self, asic: &mut X) {
        let now = asic.now();
        let Some((port, end)) = self.week.and_then(|week| week.way(now)) else {
            return;
        };
        let speed = asic.ports()[port as usize].speed();
        // what would not be across in time waits
        let in_time = |packet: &mut PacketOf<Segment, Tor>| {
            now + speed.time(packet.bytes.into()) + NEAR <= end
        };
        if !self.busy[port as usize]
            && let Some(packet) = self.queue.pop_front_if(in_time)
        {
            self.busy[port as usize] = true;
            asic.send(port, packet);
            asic.notify_idle(port);
        }
    }

    /// until the next circuit comes or goes
    fn wait<X: Asic<Segment, Tor>>(asic: &mut X) {
        let within = asic.now().as_ps() % SLOT;
        let night = NIGHT.as_ps();
        let next = if within < night { night } else { SLOT };
        asic.timer(Duration::from_ps(next - within), ());
    }
}

impl Program<Segment> for Tor {
    /// when the packet came to the switch of its rack
    type Shim = Time;
    type Message = Infallible;
    type Timer = ();
    type Input = Week;
    type Record = Infallible;
    type Egress = ();

    fn input<X: Asic<Segment, Self>>(&mut self, week: Week, asic: &mut X) {
        self.week = Some(week);
        Tor::wait(asic);
    }

    fn packet<X: Asic<Segment, Self>>(
        &mut self,
        from: u32,
        mut packet: PacketOf<Segment, Self>,
        asic: &mut X,
    ) {
        let now = asic.now();
        let (Some(week), Some((header, shim))) = (self.week, packet.header.transport()) else {
            return asic.forward(packet);
        };
        if from <= BACK {
            match header {
                Segment::Data { .. } => {
                    let delay = (now - *shim).as_ps() / 1_000;
                    self.delays.push(delay as u32);
                }
                Segment::Ack { ece, .. } if week.echo => *ece = week.ready(now),
                Segment::Ack { .. } => {}
            }
            return asic.forward(packet);
        }
        *shim = now;
        let (room, mark) = week.room[usize::from(week.ready(now))];
        if self.queue.len() >= room {
            return asic.drop(packet);
        }
        if self.queue.len() >= mark && packet.ecn == Ecn::Ect {
            packet.ecn = Ecn::Ce;
        }
        self.queue.push_back(packet);
        self.serve(asic);
    }

    fn timer<X: Asic<Segment, Self>>(&mut self, (): (), asic: &mut X) {
        self.serve(asic);
        Tor::wait(asic);
    }

    fn port_idle<X: Asic<Segment, Self>>(&mut self, port: u32, asic: &mut X) {
        self.busy[port as usize] = false;
        self.serve(asic);
    }
}

/// Reno with twice the window while ACKs have ECE
#[derive(Clone, Copy)]
struct Retcp {
    reno: Algorithm,
    doubled: bool,
}

impl CongestionControl for Retcp {
    fn on_ack(&mut self, window: &mut Window, ack: &Ack) {
        self.reno.on_ack(window, ack);
        if self.doubled != ack.ece {
            self.doubled = ack.ece;
            window.cwnd = match ack.ece {
                true => window.cwnd * 2,
                false => (window.cwnd / 2).max(ack.mss),
            };
        }
    }

    fn reduce(&mut self, cause: Cause, window: &Window, flight: u64, mss: u64) -> u64 {
        self.reno.reduce(cause, window, flight, mss)
    }
}

fn run<C>(congestion: C, tcp: Config, week: Week, weeks: u64) -> Result<(), Box<dyn Error>>
where
    C: CongestionControl + Send + Sync,
{
    let link = |speed: Speed, delay| Link {
        speed,
        preamble: 0,
        ifg: 0,
        delay,
        loss: LossModel::None,
    };
    let queue = [Queue::new(1 << 30)];
    let tor = Tor {
        week: None,
        queue: VecDeque::new(),
        busy: [false; 2],
        delays: Vec::new(),
    };
    let mut network = Network::with_program(1, tor);
    let core = network.switch(Duration::ZERO);
    let racks = [(); 2].map(|()| network.switch(Duration::ZERO));
    let ocs = network.ocs(NIGHT);
    for rack in racks {
        network.link(rack, core, link(PACKET, PACKET_DELAY), &queue)?;
        let far = CIRCUIT_DELAY - NEAR;
        network.fiber(rack, ocs, link(CIRCUIT, NEAR), &queue, Duration::ZERO)?;
        network.fiber(rack, ocs, link(CIRCUIT, far), &queue, Duration::ZERO)?;
    }
    for rack in racks {
        for _ in 0..HOSTS_PER_RACK {
            let tcp = Tcp::new(tcp, congestion.clone());
            let link = link(HOST, Duration::from_ns(1));
            network.host(rack, link, (&queue, &queue), tcp, ())?;
        }
    }
    // a circuit from the first rack to the second in the last slot, and one back in the others,
    // as in the paper's testbed
    let mut matchings = vec![vec![None, Some(2), Some(1), None]; SLOTS as usize];
    matchings[SLOTS as usize - 1] = vec![Some(3), None, None, Some(0)];
    let rotation = RotorSchedule {
        first: Time::from_ps(SLOT),
        slot: Duration::from_ps(SLOT),
        matchings,
    };
    network.rotate(ocs, rotation)?;
    network.program_input(Time::ZERO, racks[0], week)?;
    let days = (0, SLOTS - 2);
    network.program_input(Time::ZERO, racks[1], Week { days, ..week })?;
    for host in 0..HOSTS_PER_RACK {
        let flow = Flow {
            dst: HostId(HOSTS_PER_RACK + host),
            id: 0,
            size: 1 << 50,
        };
        // not all at one moment
        let at = Time::ZERO + Duration::from_ns(1_237).times(host.into());
        network.start(at, HostId(host), flow)?;
    }
    let (inputs, nodes) = network.build()?;
    let mut run = Parallel::new(inputs, 1);
    run.run(Time::from_ps(weeks * SLOTS * SLOT), &mut ())?;

    let [from, to] = [1, 2].map(|at| run.node(nodes.switches[at][0]).switch().ok_or("a switch"));
    let (from, to) = (from?, to?);
    let bytes = from.ports()[OUT as usize].counters().bytes;
    let used = CIRCUIT.time(bytes).as_ps() as f64 / (weeks * DAY.as_ps()) as f64;
    let mut delays = to.program().delays.clone();
    delays.sort_unstable();
    let quantile = |percent| f64::from(delays[delays.len() * percent / 100]) / 1e3;
    let ocs = run.node(nodes.ocs[0]).ocs().ok_or("a circuit switch")?;
    println!(
        "{:.1}% of the circuit, {:.0} us, {:.0} us, {} met no circuit",
        used * 100.0,
        quantile(50),
        quantile(99),
        ocs.counters().no_circuit
    );
    Ok(())
}

fn main() -> Result<(), Box<dyn Error>> {
    let mut arguments = std::env::args().skip(1);
    let congestion = arguments.next().unwrap_or("retcp".into());
    let mut next = |default: u64| arguments.next().map_or(Ok(default), |value| value.parse());
    let (small, large) = (next(SMALL as u64)? as usize, next(LARGE as u64)? as usize);
    let (ahead, weeks) = (Duration::from_us(next(150)?), next(3_000)?);
    let mut week = Week {
        days: (SLOTS - 1, SLOTS - 1),
        room: [(small, usize::MAX), (large, usize::MAX)],
        ahead,
        echo: false,
    };
    match congestion.as_str() {
        "cubic" => run(rfc_9438::CUBIC, TCP, week, weeks),
        "reno" => run(linux_6_18::RENO, TCP, week, weeks),
        "bbr" => run(bbr_2016::bbr(1), TCP, week, weeks),
        "vegas" => run(ns_3_49::VEGAS, TCP, week, weeks),
        "dctcp" => {
            let dctcp = Some(linux_6_18::DCTCP);
            week.room = [(small, MARKS[0]), (large, MARKS[1])];
            run(linux_6_18::RENO, Config { dctcp, ..TCP }, week, weeks)
        }
        "retcp" => {
            week.echo = true;
            let retcp = Retcp {
                reno: linux_6_18::RENO,
                doubled: false,
            };
            run(retcp, TCP, week, weeks)
        }
        other => Err(format!("no congestion control '{other}'").into()),
    }
}
