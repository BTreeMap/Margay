//! a switch whose ports share nothing serves each on its own, and the kernel takes it in two
//! parts where that makes its steps longer. a program that needs all events of the switch in
//! order, here one that does nothing, has them in order. every packet fares the same in both

mod common;

use common::Both;
use margay::kernel::{Duration, Time};
use margay::model::presets::ieee_802_3dj_2026::ethernet;
use margay::model::presets::{csg_htsim_841d9e7, dctcp_2010, ns2_xpass_f4e38bc, uet_htsim_65ea315};
use margay::model::tcp::{self, Algorithm};
use margay::model::{
    Alpha, Buffer, ExpressPass, FatTree, Flow, HostId, LeafSpine, Link, LossModel, MarkAt, Marking,
    MessageHandler, Multipath, Ndp, Network, OpenLoop, Pfc, PortCounters, PortId, Program, Queue,
    QueueDiscipline, Random, Rate, Record, RoundRobin, Shaper, Speed, SwitchId, Tcp, Transport,
    Trimming, Uet, WhileDown, Xoff, open_loop,
};
use std::convert::Infallible;
use std::fmt::Debug;
use std::num::NonZeroU64;

#[derive(Clone)]
struct Whole;

impl<H> Program<H> for Whole {
    type Shim = ();
    type Message = Infallible;
    type Timer = Infallible;
    type Input = Infallible;
    type Record = Infallible;
    type PortState = ();

    const PICKS_NEXT_HOPS: bool = false;
    const FLOWS_BY_ENTROPY: bool = false;
}

/// a program that does nothing
trait Idle<H>:
    Program<H, Shim = (), Message = Infallible, Timer = Infallible, Input = Infallible>
    + Program<H, Record = Infallible, PortState = ()>
    + Send
{
}

impl<H> Idle<H> for () {}
impl<H> Idle<H> for Whole {}

const LINK: Link = ethernet(100, Duration::from_ns(500));

const fn trimming(packets: u64) -> [Queue; 2] {
    let trimming = Some(Trimming {
        bytes: 64,
        class: 0,
        newest: true,
        last_hop: true,
    });
    let data = Queue {
        trimming,
        ..Queue::new(packets * 9_000)
    };
    [Queue::new(packets * 18_000), data]
}

const ROOMY: [Queue; 2] = [Queue::new(1 << 40); 2];

const LEAF_SPINE: LeafSpine = LeafSpine {
    leaves: 2,
    spines: 3,
    hosts_per_leaf: 4,
    planes: 1,
    latency: Duration::from_ns(500),
    host_link: LINK,
    fabric_link: LINK,
    switch_queues: &ROOMY,
    host_queues: &ROOMY,
};
const FAT_TREE: FatTree = FatTree {
    k: 4,
    hosts_per_edge: 2,
    latency: Duration::ZERO,
    host_link: LINK,
    fabric_link: LINK,
    switch_queues: &ROOMY,
    host_queues: &ROOMY,
};

/// what happened: the records of transports by host, what became of packets, and what each
/// port of each switch counted
#[derive(PartialEq, Debug)]
struct Outcome<R> {
    done: Vec<(Time, usize, R)>,
    losses: Vec<(Time, String)>,
    ports: Vec<Vec<PortCounters>>,
}

/// step of the kernel, events, outcome
type Ran<R> = (Duration, u64, Outcome<R>);

/// `far`: hosts take 2 us to send, longer than a packet goes between two switches
fn run<T, S>(mut network: Network<T, (), S>, far: bool) -> Ran<T::Record>
where
    T: MessageHandler<Infallible> + Clone + Send,
    T::Header: Clone + Send,
    T::Timer: Clone + Send,
    T::Record: Clone + Send + PartialEq + Debug,
    S: Idle<T::Header>,
{
    let ports = (0..16).flat_map(|host| [0, 1].map(|port| PortId::Host(HostId(host), port)));
    for port in ports.filter(|_| far) {
        if let Ok(link) = network.link_from(port) {
            link.delay = link.delay + Duration::from_us(2);
        }
    }
    let (inputs, nodes) = network.build().unwrap();
    let mut run = Both::on(inputs, &[1, 2]);
    let (_, step) = run.pass();
    let mut trace = Vec::new();
    run.run(Time::MAX, &mut trace).unwrap();
    let (mut done, mut losses) = (Vec::new(), Vec::new());
    for (time, node, record) in trace {
        match record {
            Record::Transport(record) => {
                let host = nodes.hosts.iter().position(|host| *host == node);
                done.push((time, host.unwrap(), record));
            }
            Record::Loss(loss) => losses.push((time, format!("{loss:?}"))),
            _ => {}
        }
    }
    losses.sort();
    let ports = nodes.switches.iter().map(|switch| {
        let ports = run.node(*switch).ports();
        ports.map(|port| port.counters()).collect()
    });
    let ports = ports.collect();
    let outcome = Outcome {
        done,
        losses,
        ports,
    };
    (step, run.events(), outcome)
}

/// `cuts`: of cables at a switch in two parts, an event of each part
fn alike<R: PartialEq + Debug>(far: bool, cuts: u64, apart: Ran<R>, whole: Ran<R>) {
    assert_eq!(apart.0 > whole.0, far, "{:?} and {:?}", apart.0, whole.0);
    assert_eq!(apart.1, whole.1 + cuts, "events");
    assert!(apart.2.done.len() > 10 && !apart.2.losses.is_empty());
    assert_eq!(apart.2, whole.2);
}

/// 15 senders to one receiver and a permutation at once. queues of eight packets trim, and
/// draw which packet to cut. a cable is cut and mended
#[test]
fn ndp_on_a_fat_tree() {
    fn network<S: Program<<Ndp as Transport>::Header>>(program: S) -> Network<Ndp, (), S> {
        let mut network = Network::with_program(3, program);
        network.multipath(Multipath::SourceRouting);
        let config = csg_htsim_841d9e7::ndp(LINK.speed);
        let host = |number| (Ndp::new(config, Random::new(3, number, 0)), ());
        let fabric = FatTree {
            latency: Duration::from_ns(500),
            switch_queues: &trimming(8),
            ..FAT_TREE
        };
        let tree = fabric.build(&mut network, host).unwrap();
        for (host, from) in (0..).zip(&tree.hosts) {
            for (id, to) in [(0, 0), (1, (host + 5) % 16)] {
                let flow = Flow {
                    dst: tree.hosts[to],
                    id,
                    size: 300_000,
                };
                if to != host {
                    network.start(Time::ZERO, *from, flow).unwrap();
                }
            }
        }
        let us = |us| Time::ZERO + Duration::from_us(us);
        network
            .cable_down(us(40), (SwitchId(5), 1), us(90))
            .unwrap();
        network
    }
    for (far, cuts) in [(false, 0), (true, 2)] {
        alike(far, cuts, run(network(()), far), run(network(Whole), far));
    }
}

/// DCTCP by ECMP between two leaves. links lose packets now and then
#[test]
fn dctcp_on_a_leaf_spine() {
    fn network<S: Program<<Tcp as Transport>::Header>>(program: S) -> Network<Tcp, (), S> {
        let mut network = Network::with_program(4, program);
        let config = tcp::Config {
            ecn: tcp::EcnMode::Dctcp(dctcp_2010::DCTCP),
            ..tcp::Config::new(dctcp_2010::MIN_RTO)
        };
        let marks = [Queue {
            marking: Some(dctcp_2010::MARKING_10G),
            ..Queue::new(300_000)
        }];
        let lossy = Link {
            loss: LossModel::Bernoulli(1 << 20),
            ..LINK
        };
        let host = |_| (Tcp::new(config, Algorithm::RENO), ());
        let fabric = LeafSpine {
            fabric_link: lossy,
            switch_queues: &marks,
            ..LEAF_SPINE
        };
        let made = fabric.build(&mut network, host).unwrap();
        for host in 0..8 {
            for id in 0..4 {
                let flow = Flow {
                    dst: made.hosts[(host + 3 + id as usize) % 8],
                    id,
                    size: 2_000_000,
                };
                let at = Time::ZERO + Duration::from_us(u64::from(id) * 20);
                network.start(at, made.hosts[host], flow).unwrap();
            }
        }
        network
    }
    for far in [false, true] {
        alike(far, 0, run(network(()), far), run(network(Whole), far));
    }
}

/// UET sprayed over two planes of cut-through switches, all hosts to all others, with a
/// spine that fails and comes back
#[test]
fn uet_on_two_planes() {
    fn network<S: Program<<Uet as Transport>::Header>>(program: S) -> Network<Uet, (), S> {
        let mut network = Network::with_program(5, program);
        network.cut_through(64);
        let speed = Speed::gbps(200);
        let rtt = Duration::from_us(10);
        let config = uet_htsim_65ea315::uet(speed, rtt, 250_000, true);
        let host = |number| (Uet::new(config, Random::new(5, number, 0)), ());
        let fabric = LeafSpine {
            leaves: 3,
            spines: 2,
            hosts_per_leaf: 3,
            planes: 2,
            switch_queues: &trimming(20),
            ..LEAF_SPINE
        };
        let made = fabric.build(&mut network, host).unwrap();
        for from in &made.hosts {
            for HostId(id) in made.hosts.iter().filter(|to| *to != from) {
                let flow = Flow {
                    dst: HostId(*id),
                    id: *id,
                    size: 400_000,
                };
                network.start(Time::ZERO, *from, flow).unwrap();
            }
        }
        let us = |us| Time::ZERO + Duration::from_us(us);
        network
            .switch_down(us(30), made.spines[1], us(300))
            .unwrap();
        network
    }
    for (far, cuts) in [(false, 0), (true, 3)] {
        alike(far, cuts, run(network(()), far), run(network(Whole), far));
    }
}

/// ExpressPass from every host to 2 others. shapers hold credits back, and drop them
#[test]
fn expresspass_on_a_fat_tree() {
    use ns2_xpass_f4e38bc::{LINK, expresspass, queues};
    fn network<S>(program: S) -> Network<ExpressPass, (), S>
    where
        S: Program<<ExpressPass as Transport>::Header>,
    {
        let mut network = Network::with_program(5, program);
        network.multipath(Multipath::SourceRouting);
        let host = |number| {
            (
                ExpressPass::new(expresspass(LINK.speed), Random::new(5, number, 0)),
                (),
            )
        };
        let queues = queues(LINK.speed);
        let fabric = FatTree {
            switch_queues: &queues,
            host_queues: &queues,
            ..FAT_TREE
        };
        let tree = fabric.build(&mut network, host).unwrap();
        for (host, from) in (0..).zip(&tree.hosts) {
            for (id, to) in [(host % 4, 0), (4 + host % 4, (host + 5) % 16)] {
                let flow = Flow {
                    dst: tree.hosts[to as usize],
                    id,
                    size: 300_000,
                };
                if to != host {
                    network.start(Time::ZERO, *from, flow).unwrap();
                }
            }
        }
        network
    }
    for far in [false, true] {
        alike(far, 0, run(network(()), far), run(network(Whole), far));
    }
}

/// leaves 1 and 2 have no spine in common, so what one sends the other goes down to leaf 0 and
/// up again. that leaf has to be taken whole
#[test]
fn dctcp_down_and_up_again() {
    fn network<S: Program<<Tcp as Transport>::Header>>(program: S) -> Network<Tcp, (), S> {
        let mut network = Network::with_program(6, program);
        let config = tcp::Config {
            ecn: tcp::EcnMode::Dctcp(dctcp_2010::DCTCP),
            ..tcp::Config::new(dctcp_2010::MIN_RTO)
        };
        let queues = [Queue {
            marking: Some(dctcp_2010::MARKING_10G),
            ..Queue::new(100_000)
        }];
        let [spine, other, both, one, two] = [(); 5].map(|()| network.switch(Duration::ZERO));
        for (leaf, spine) in [(both, spine), (both, other), (one, spine), (two, other)] {
            network.link(leaf, spine, LINK, &queues).unwrap();
        }
        let mut hosts = Vec::new();
        for leaf in [both, one, two].into_iter().cycle().take(9) {
            let transport = Tcp::new(config, Algorithm::RENO);
            let queues = (&queues[..], &ROOMY[..1]);
            hosts.push(network.host(leaf, LINK, queues, transport, ()).unwrap());
        }
        for (host, from) in (0..).zip(&hosts) {
            for id in 0..3 {
                let flow = Flow {
                    dst: hosts[(host + 1 + id) % 9],
                    id: id as u32,
                    size: 1_000_000,
                };
                network.start(Time::ZERO, *from, flow).unwrap();
            }
        }
        network
    }
    let step = |far| {
        let (apart, whole) = (run(network(()), far), run(network(Whole), far));
        let step = apart.0;
        alike(false, 0, apart, whole);
        step
    };
    assert_eq!(step(false), step(true));
}

/// draws a network
struct Dice(Random);

impl Dice {
    fn between(&mut self, least: u64, most: u64) -> u64 {
        least + self.0.below(most - least + 1)
    }

    fn one<T: Copy>(&mut self, of: &[T]) -> T {
        of[self.0.below(of.len() as u64) as usize]
    }

    fn is(&mut self, percent: u64) -> bool {
        self.0.below(100) < percent
    }

    fn some<T>(&mut self, percent: u64, what: impl FnOnce(&mut Dice) -> T) -> Option<T> {
        self.is(percent).then(|| what(self))
    }

    fn time(&mut self, us: u64) -> Time {
        Time::from_ps(self.0.below(us * 1_000_000))
    }

    fn cable(&mut self, gbps: u64) -> Link {
        let most = self.one(&[20, 500, 3_000]);
        ethernet(gbps, Duration::from_ns(self.between(1, most)))
    }

    fn link(&mut self) -> Link {
        let loss = match self.between(0, 14) {
            0 => LossModel::Every(NonZeroU64::new(self.between(5, 40)).unwrap()),
            1 => LossModel::Bernoulli(self.between(1, 1 << 28) as u32),
            2 => LossModel::LinkLayerRetry {
                chance: self.between(1, 1 << 28) as u32,
                turnaround: Duration::from_ns(self.between(0, 2_000)),
            },
            _ => LossModel::None,
        };
        let gbps = self.one(&[10, 25, 100, 400, 3_200]);
        Link {
            loss,
            ..self.cable(gbps)
        }
    }

    /// those of a port, for `classes`. bit `c` of `lossless`: class `c` is under PFC.
    /// `ranks`: packets may be served by rank
    fn queues(&mut self, classes: u64, lossless: u32, ranks: bool) -> Vec<Queue> {
        // the last classes take turns
        let turns = self.between(0, 3 * classes);
        let queue = |class: u64| {
            let mut queue = Queue::new(self.between(3_000, 60_000));
            queue.marking = self.some(40, |dice| {
                let kmin = dice.between(0, 15_000);
                Marking {
                    kmin,
                    kmax: kmin + dice.one(&[0, 5_000, 20_000]),
                    pmax: dice.one(&[Marking::ALWAYS, 200_000]),
                    at: dice.one(&[MarkAt::Enqueue, MarkAt::Dequeue, MarkAt::Port]),
                    last_hop: dice.is(80),
                }
            });
            if class >= turns {
                let by = [RoundRobin::Packet, RoundRobin::Deficit(1_500)];
                queue.round_robin = Some(self.one(&by));
            }
            if lossless >> class & 1 != 0 {
                queue.size = 1 << 40;
                return queue;
            }
            match self.between(0, 5) {
                0 if class > 0 && lossless & 1 == 0 => {
                    queue.trimming = Some(Trimming {
                        bytes: 64,
                        class: 0,
                        newest: self.is(50),
                        last_hop: self.is(50),
                    });
                }
                1 if ranks && class < turns => queue.discipline = QueueDiscipline::Pfabric,
                2 => {
                    queue.shaper = Some(Shaper {
                        rate: Rate::gbps(self.one(&[1, 8, 40])),
                        burst: self.between(4_000, 20_000) as u32,
                    });
                }
                _ => {}
            }
            queue
        };
        (0..classes).map(queue).collect()
    }

    fn buffer(&mut self, lossless: u32) -> Buffer {
        let alpha = |dice: &mut Dice| dice.one(&[Alpha(1, 8), Alpha(1, 1), Alpha(8, 1)]);
        Buffer {
            alpha: self.some(50, alpha),
            pfc: (lossless != 0).then(|| Pfc {
                classes: lossless,
                xoff: match self.is(50) {
                    true => Xoff::Bytes(self.between(5_000, 40_000)),
                    false => Xoff::Free(alpha(self)),
                },
                resume: self.between(0, 5_000),
            }),
            ..Buffer::new(self.one(&[20_000, 100_000, 1 << 40]))
        }
    }

    /// hosts at one switch that send to the first of them about as much as its link carries, and
    /// the us that this takes
    fn port(&mut self) -> (Network<OpenLoop>, u64) {
        let mut network = Network::new(self.between(0, 1_000));
        // at 128, 3,200 and 12,800 Gb/s a byte takes no whole ps
        let gbps = self.one(&[10, 100, 128, 3_200, 12_800]);
        let mut link = self.cable(gbps);
        if self.is(50) {
            (link.preamble, link.ifg) = (0, 0);
        }
        let classes = self.between(1, 3);
        let switch = network.switch(Duration::from_ns(self.between(0, 600)));
        let mut hosts = Vec::new();
        for _ in 0..self.between(3, 9) {
            let bytes = self.one(&[100, 500, 4_000]);
            let (bytes, class) = (self.between(bytes / 2, bytes), self.between(0, classes - 1));
            let host = OpenLoop::new(open_loop::Config {
                mss: bytes as u32 - 40,
                header: 40,
                class: class as u8,
                spray: false,
            });
            let mut queues = self.queues(classes, 0, false);
            for queue in &mut queues {
                queue.size = self.between(4_000, 20_000);
            }
            hosts.push((network.host(switch, link, (&queues, &queues), host, ())).unwrap());
        }
        let sizes: Vec<u64> = (0..self.between(5, 40))
            .map(|_| self.between(1, 9_000))
            .collect();
        // with headers
        let ns = sizes.iter().sum::<u64>() * 9 / gbps;
        let window = ns * self.between(50, 150) / 100 + 1;
        let mut starts: Vec<u64> = sizes.iter().map(|_| self.0.below(window)).collect();
        starts.sort_unstable();
        for (id, (start, size)) in (0..).zip(starts.into_iter().zip(sizes)) {
            let from = self.between(1, hosts.len() as u64 - 1);
            let (start, dst) = (Time::ZERO + Duration::from_ns(start), hosts[0]);
            let flow = Flow { dst, id, size };
            network.start(start, hosts[from as usize], flow).unwrap();
        }
        (network, window / 1_000 + 1)
    }

    /// switches with 3 hosts each, joined by cables and perhaps by a circuit switch, with
    /// flows, outages and changes of circuits
    fn network(&mut self) -> Network<OpenLoop> {
        let mut network = Network::new(self.between(0, 1_000));
        let by = [
            Multipath::Ecmp,
            Multipath::SourceRouting,
            Multipath::RoundRobin,
        ];
        let by = self.one(&by);
        network.multipath(by);
        if self.is(20) {
            network.cut_through(64);
        }
        let (classes, ranks) = (self.between(1, 3), by != Multipath::SourceRouting);
        let has_circuits = self.is(30);
        let lossless = match !has_circuits && self.is(30) {
            true => self.between(1, (1 << classes) - 1) as u32,
            false => 0,
        };
        if lossless != 0 || self.is(50) {
            network.buffer(self.buffer(lossless));
        }

        let latency = Duration::from_ns(self.between(0, 600));
        let count = self.between(2, 4);
        let switches: Vec<SwitchId> = (0..count).map(|_| network.switch(latency)).collect();
        let ocs = has_circuits.then(|| {
            let ocs = network.ocs(Duration::from_ns(self.between(0, 2_000)));
            for switch in &switches {
                let (cable, queues) = (self.cable(100), self.queues(classes, lossless, ranks));
                (network.fiber(*switch, ocs, cable, &queues, Duration::ZERO)).unwrap();
            }
            if self.is(70) {
                let packets = self.one(&[WhileDown::Hold, WhileDown::Drop]);
                network.detect_loss_of_signal(ocs, packets).unwrap();
            }
            network.connect(ocs, 0, 1).unwrap();
            ocs
        });
        for (at, switch) in switches.iter().enumerate().skip(1) {
            for _ in 0..self.between(1, 2) {
                let (to, link) = (self.one(&switches[..at]), self.link());
                let queues = self.queues(classes, lossless, ranks);
                network.link(*switch, to, link, &queues).unwrap();
            }
        }
        let mut hosts = Vec::new();
        for switch in &switches {
            for _ in 0..3 {
                let (bytes, class) = (self.between(200, 4_000), self.between(0, classes - 1));
                let host = OpenLoop::new(open_loop::Config {
                    mss: bytes as u32 - 64,
                    header: 64,
                    class: class as u8,
                    spray: self.is(50),
                });
                let queues = [(); 2].map(|()| self.queues(classes, lossless, ranks));
                let queues = (&queues[0][..], &queues[1][..]);
                hosts.push((network.host(*switch, self.link(), queues, host, ())).unwrap());
            }
        }

        let mut starts: Vec<Time> = (0..self.between(10, 60)).map(|_| self.time(40)).collect();
        starts.sort_unstable();
        for (id, start) in (0..).zip(starts) {
            let (from, to) = (
                self.between(0, 3 * count - 1),
                self.between(1, 3 * count - 1),
            );
            let flow = Flow {
                dst: hosts[((from + to) % (3 * count)) as usize],
                id,
                size: self.between(1, 60_000),
            };
            network.start(start, hosts[from as usize], flow).unwrap();
        }
        for _ in 0..self.between(0, 4) {
            let (switch, time, until) = (self.one(&switches), self.time(60), self.time(90));
            let port = PortId::from((switch, self.between(0, 3) as u32));
            let packets = self.one(&[WhileDown::Hold, WhileDown::Drop]);
            // some name a port of a circuit switch, or are over before they begin
            let _ = match self.between(0, 2) {
                0 => network.cable_down(time, port, until),
                1 => network.switch_down(time, switch, until),
                _ => network.link_down(time, port, until, packets),
            };
        }
        for ocs in ocs.iter().cycle().take(self.between(0, 4) as usize) {
            let to = self.some(70, |dice| dice.between(1, count - 1) as u32);
            network.reconfigure(self.time(80), *ocs, 0, to).unwrap();
        }
        network
    }
}

/// packets lost, marked and paused of all ports
fn fares_the_same(network: Network<OpenLoop>, dice: &mut Dice, us: u64) -> [u64; 3] {
    let (inputs, _) = network.build().unwrap();
    let mut run = Both::on(inputs, &[1, 2]);
    let step = Duration::from_ns(dice.between(us * 30, us * 300));
    let mut stop = Time::ZERO;
    while run.next_event().is_some() {
        stop = match stop < Time::ZERO + Duration::from_us(us) {
            true => stop + step,
            false => Time::MAX,
        };
        run.run(stop, &mut Vec::new()).unwrap();
        run.each(|node| {
            let ports = node.ports().map(|port| {
                let queued = [0, 1, 2].map(|class| port.class_queue_length(class));
                (port.counters(), queued)
            });
            let peak = node.switch().and_then(|switch| switch.buffer_peak());
            (ports.collect::<Vec<_>>(), peak)
        });
    }
    let ports = run.nodes().flat_map(|node| node.ports());
    let counts = ports.map(|port| {
        let counters = port.counters();
        let lost = counters.dropped + counters.trimmed;
        [lost, counters.marked, counters.pauses]
    });
    counts.fold([0; 3], |all, port| [0, 1, 2].map(|at| all[at] + port[at]))
}

#[test]
fn any_network_fares_the_same_in_both_orders() {
    let mut counts = [0; 3];
    for seed in 0..400 {
        let dice = &mut Dice(Random::new(seed, 0, 0));
        let network = dice.network();
        let ran = fares_the_same(network, dice, 100);
        counts = [0, 1, 2].map(|at| counts[at] + ran[at]);
    }
    let [lost, marked, paused] = counts;
    assert!(
        lost > 10_000 && marked > 1_000 && paused > 100,
        "{counts:?}"
    );
}

#[test]
fn any_port_fares_the_same_in_both_orders() {
    let mut counts = [0; 3];
    for seed in 0..600 {
        let dice = &mut Dice(Random::new(seed, 1, 0));
        let (network, us) = dice.port();
        let ran = fares_the_same(network, dice, us);
        counts = [0, 1, 2].map(|at| counts[at] + ran[at]);
    }
    let [lost, marked, _] = counts;
    assert!(lost > 10_000 && marked > 10_000, "{counts:?}");
}
