//! a switch whose ports share nothing runs as one node for each port. a program that needs
//! the switch whole, here one that does nothing, keeps it one node. every packet fares the
//! same in both

use margay::kernel::{Duration, Sequential, Time};
use margay::model::presets::{csg_htsim_841d9e7, dctcp_2010, uet_htsim_65ea315};
use margay::model::tcp::{self, Algorithm};
use margay::model::{
    Arrivals, Counters, FatTree, Flow, Hears, HostId, LeafSpine, Link, Loss, Multipath, Ndp,
    Network, Program, Queue, Random, Record, Speed, SwitchId, Tcp, Transport, Trim, Uet,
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

const LINK: Link = Link {
    speed: Speed::gbps(100),
    preamble: 8,
    ifg: 12,
    delay: Duration::from_ns(500),
    loss: Loss::None,
};

const fn trimming(packets: u64) -> [Queue; 2] {
    let trim = Some(Trim {
        bytes: 64,
        class: 0,
        newest: true,
        last_hop: true,
    });
    let data = Queue {
        trim,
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
    faults: Vec<(Time, String)>,
    ports: Vec<Vec<Counters>>,
}

fn run<T, S>(network: Network<T, Arrivals, S>) -> (usize, Outcome<T::Record>)
where
    T: Hears<<S as Program<<T as Transport>::Header>>::Message>,
    S: Program<T::Header>,
{
    let built = network.build().unwrap();
    let mut run = Sequential::new(built.inputs);
    let mut trace = Vec::new();
    run.run(Time::MAX, &mut trace).unwrap();
    let (mut done, mut faults) = (Vec::new(), Vec::new());
    for (time, node, record) in trace {
        match record {
            Record::Transport(record) => {
                let host = built.hosts.iter().position(|host| *host == node);
                done.push((time, host.unwrap(), record));
            }
            Record::Fault(fault) => faults.push((time, format!("{fault:?}"))),
            _ => {}
        }
    }
    faults.sort();
    let ports = built.switches.iter().map(|ports| {
        let ports = (0..).zip(ports);
        let counters = ports.map(|(port, node)| run.node(*node).port(port).counters());
        counters.collect()
    });
    let ports = ports.collect();
    let outcome = Outcome {
        done,
        faults,
        ports,
    };
    (run.nodes().count(), outcome)
}

fn alike<R: PartialEq + Debug>(split: (usize, Outcome<R>), whole: (usize, Outcome<R>)) {
    assert!(split.0 > whole.0, "{} nodes, {}", split.0, whole.0);
    assert!(split.1.done.len() > 10 && !split.1.faults.is_empty());
    assert_eq!(split.1, whole.1);
}

/// 15 senders to one receiver and a permutation at once. queues of eight packets trim, and
/// draw which packet to cut. a cable is cut and mended
#[test]
fn ndp_on_a_fat_tree() {
    fn network<S: Program<<Ndp as Transport>::Header>>(program: S) -> Network<Ndp, Arrivals, S> {
        let mut network = Network::with_program(3, program);
        network.multipath(Multipath::SourceRouting);
        let config = csg_htsim_841d9e7::ndp(LINK.speed);
        let stack = |host| (Ndp::new(config, Random::new(3, host, 0)), Arrivals);
        let switch = (Duration::from_ns(500), LINK);
        let queues = (&trimming(8)[..], &ROOMY[..]);
        let tree = FatTree::new(&mut network, 4, switch, queues, stack).unwrap();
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
        network.cut(us(40), (SwitchId(5), 1), us(90)).unwrap();
        network
    }
    alike(run(network(())), run(network(Whole)));
}

/// DCTCP by ECMP between two leaves. links lose packets now and then
#[test]
fn dctcp_on_a_leaf_spine() {
    fn network<S: Program<<Tcp as Transport>::Header>>(program: S) -> Network<Tcp, Arrivals, S> {
        let mut network = Network::with_program(4, program);
        let config = tcp::Config::new(dctcp_2010::MIN_RTO, Some(dctcp_2010::DCTCP));
        let marks = [Queue {
            marking: Some(dctcp_2010::MARKING_10G),
            ..Queue::new(300_000)
        }];
        let lossy = Link {
            loss: Loss::Bernoulli(1 << 20),
            ..LINK
        };
        let stack = |_| (Tcp::new(config, Algorithm::RENO), Arrivals);
        let links = (Duration::from_ns(500), LINK, lossy);
        let queues = (&marks[..], &ROOMY[..]);
        let made = LeafSpine::new(&mut network, (2, 3, 4), links, queues, stack).unwrap();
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
    alike(run(network(())), run(network(Whole)));
}

/// UET sprayed over two planes of cut-through switches, all hosts to all others, with a
/// spine that fails and comes back
#[test]
fn uet_on_two_planes() {
    fn network<S: Program<<Uet as Transport>::Header>>(program: S) -> Network<Uet, Arrivals, S> {
        let mut network = Network::with_program(5, program);
        network.cut_through(64);
        let speed = Speed::gbps(200);
        let rtt = Duration::from_us(10);
        let config = uet_htsim_65ea315::uet(speed, rtt, 250_000, true);
        let stack = |host| (Uet::new(config, Random::new(5, host, 0)), Arrivals);
        let links = (Duration::from_ns(500), LINK, LINK);
        let queues = (&trimming(20)[..], &ROOMY[..]);
        let shape = (3, 2, 3);
        let made = LeafSpine::planes(&mut network, 2, shape, links, queues, stack).unwrap();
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
    alike(run(network(())), run(network(Whole)));
}
