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
    ExpressPass, FatTree, Flow, HostId, LeafSpine, Link, LossModel, MessageHandler, Multipath, Ndp,
    Network, PortCounters, PortId, Program, Queue, Random, Record, Speed, SwitchId, Tcp, Transport,
    Trimming, Uet,
};
use std::convert::Infallible;
use std::fmt::Debug;

#[derive(Clone)]
struct Whole;

impl<H> Program<H> for Whole {
    type Shim = ();
    type Message = Infallible;
    type Timer = Infallible;
    type Input = Infallible;
    type Record = Infallible;
    type Egress = ();
}

/// a program that does nothing
trait Idle<H>:
    Program<H, Shim = (), Message = Infallible, Timer = Infallible, Input = Infallible>
    + Program<H, Record = Infallible, Egress = ()>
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

fn alike<R: PartialEq + Debug>(far: bool, apart: Ran<R>, whole: Ran<R>) {
    assert_eq!(apart.0 > whole.0, far, "{:?} and {:?}", apart.0, whole.0);
    assert_eq!(apart.1, whole.1, "events");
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
        let switch = (Duration::from_ns(500), LINK);
        let queues = (&trimming(8)[..], &ROOMY[..]);
        let tree = FatTree::new(&mut network, 4, switch, queues, host).unwrap();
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
    for far in [false, true] {
        alike(far, run(network(()), far), run(network(Whole), far));
    }
}

/// DCTCP by ECMP between two leaves. links lose packets now and then
#[test]
fn dctcp_on_a_leaf_spine() {
    fn network<S: Program<<Tcp as Transport>::Header>>(program: S) -> Network<Tcp, (), S> {
        let mut network = Network::with_program(4, program);
        let config = tcp::Config::new(dctcp_2010::MIN_RTO, Some(dctcp_2010::DCTCP));
        let marks = [Queue {
            marking: Some(dctcp_2010::MARKING_10G),
            ..Queue::new(300_000)
        }];
        let lossy = Link {
            loss: LossModel::Bernoulli(1 << 20),
            ..LINK
        };
        let host = |_| (Tcp::new(config, Algorithm::RENO), ());
        let links = (Duration::from_ns(500), LINK, lossy);
        let queues = (&marks[..], &ROOMY[..]);
        let made = LeafSpine::new(&mut network, (2, 3, 4), links, queues, host).unwrap();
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
        alike(far, run(network(()), far), run(network(Whole), far));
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
        let links = (Duration::from_ns(500), LINK, LINK);
        let queues = (&trimming(20)[..], &ROOMY[..]);
        let shape = (3, 2, 3);
        let made = LeafSpine::multi_plane(&mut network, 2, shape, links, queues, host).unwrap();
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
    for far in [false, true] {
        alike(far, run(network(()), far), run(network(Whole), far));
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
        let switch = (Duration::ZERO, LINK);
        let queues = &queues(LINK.speed)[..];
        let tree = FatTree::new(&mut network, 4, switch, (queues, queues), host).unwrap();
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
        alike(far, run(network(()), far), run(network(Whole), far));
    }
}

/// leaves 1 and 2 have no spine in common, so what one sends the other goes down to leaf 0 and
/// up again. that leaf has to be taken whole
#[test]
fn dctcp_down_and_up_again() {
    fn network<S: Program<<Tcp as Transport>::Header>>(program: S) -> Network<Tcp, (), S> {
        let mut network = Network::with_program(6, program);
        let config = tcp::Config::new(dctcp_2010::MIN_RTO, Some(dctcp_2010::DCTCP));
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
        alike(false, apart, whole);
        step
    };
    assert_eq!(step(false), step(true));
}
