//! source routing: the numbers below the count of shortest paths name each of them once

mod common;

use common::Both;
use margay::kernel::{Duration, Time};
use margay::model::{
    Arrivals, Flow, Link, Loss, Multipath, Network, OpenLoop, Queue, Random, Speed,
};
use std::collections::BTreeSet;

const LINK: Link = Link {
    speed: Speed::gbps(800),
    preamble: 8,
    ifg: 12,
    delay: Duration::from_ns(10),
    loss: Loss::None,
};
const ROOMY: [Queue; 1] = [Queue {
    size: 1 << 30,
    marking: None,
    trim: None,
}];

/// the shortest paths from switch 0 to the last of `switches`, by the switches they pass,
/// found by walking every link of `links` onward. every link leads one hop nearer
fn walked(switches: u32, links: &[(u32, u32)]) -> BTreeSet<Vec<u32>> {
    let mut open = vec![vec![0]];
    let mut paths = BTreeSet::new();
    while let Some(path) = open.pop() {
        let at = path[path.len() - 1];
        if at == switches - 1 {
            paths.insert(path);
            continue;
        }
        for (_, to) in links.iter().filter(|(from, _)| *from == at) {
            open.push([&path[..], &[*to]].concat());
        }
    }
    paths
}

/// the switches that a packet with entropy value `entropy` passes from a host at switch 0
/// to a host at the last one, and the paths the directory counts between them
fn taken(switches: u32, links: &[(u32, u32)], entropy: u32) -> (Vec<u32>, u32) {
    let mut network = Network::new(1);
    network.multipath(Multipath::SourceRouting);
    let made: Vec<_> = (0..switches)
        .map(|_| network.switch(Duration::ZERO))
        .collect();
    for (from, to) in links {
        let (from, to) = (made[*from as usize], made[*to as usize]);
        network.link(from, to, LINK, &ROOMY).unwrap();
    }
    let hosts = [made[0], made[made.len() - 1]].map(|switch| {
        let transport = OpenLoop::new(1_000, 64, 0, false);
        let host = network.host(switch, LINK, (&ROOMY, &ROOMY), transport, Arrivals);
        host.unwrap()
    });
    // the open-loop sender gives a flow its id as entropy value
    let flow = Flow {
        dst: hosts[1],
        id: entropy,
        size: 1,
    };
    network.start(Time::ZERO, hosts[0], flow).unwrap();
    let built = network.build().unwrap();
    let ends = [hosts[0], hosts[1]].map(|host| built.directory.address(host, 0).unwrap());
    let paths = built.directory.paths(ends[0], ends[1]);
    let mut run = Both::with_checksum(built.inputs);
    run.run(Time::MAX, &mut ()).unwrap();
    let carried = |switch: &u32| {
        let node = run.node(built.switches[*switch as usize]);
        let ports = node.switch().unwrap().ports();
        ports
            .iter()
            .map(|port| port.counters().packets)
            .sum::<u64>()
            > 0
    };
    // links lead from lower switches to higher ones
    ((0..switches).filter(carried).collect(), paths)
}

/// every number below the count names a path of its own, and higher ones start over
fn names_every_path(switches: u32, links: &[(u32, u32)]) -> usize {
    let want = walked(switches, links);
    let count = want.len() as u32;
    let mut seen = BTreeSet::new();
    for entropy in 0..count {
        let (path, counted) = taken(switches, links, entropy);
        assert_eq!(counted, count, "{links:?}");
        assert!(
            seen.insert(path),
            "entropy {entropy} takes a path taken before: {links:?}"
        );
    }
    assert_eq!(seen, want, "{links:?}");
    for entropy in [count, 3 * count + 1, u32::MAX] {
        assert!(want.contains(&taken(switches, links, entropy).0));
    }
    want.len()
}

/// 0-1-3-5, 0-2-3-5 and 0-2-4-5: of the two next hops of switch 0, one leads to one path
/// and the other to two
#[test]
fn next_hops_that_lead_to_unlike_numbers_of_paths_share_no_path() {
    let links = [(0, 1), (0, 2), (1, 3), (2, 3), (2, 4), (3, 5), (4, 5)];
    assert_eq!(names_every_path(6, &links), 3);
}

/// layers of one to four switches between the two ends, and between two layers in a row
/// each link with a chance of one half, and at least one from every switch and into every
/// switch, so that every path is a shortest one
#[test]
fn random_layers_are_routed_in_full() {
    let mut random = Random::new(7, 0, 0);
    let mut below = |bound: u32| random.below(bound.into()) as u32;
    let mut most = 0;
    for _ in 0..40 {
        // the widths, then the switches of each layer
        let mut widths = vec![1];
        widths.extend(
            (0..1 + below(3))
                .map(|_| 1 + below(4))
                .collect::<Vec<u32>>(),
        );
        widths.push(1);
        let mut switches = 0;
        let layer = |width| {
            switches += width;
            switches - width..switches
        };
        let layers: Vec<_> = widths.into_iter().map(layer).collect();
        let mut links = BTreeSet::new();
        for pair in layers.windows(2) {
            for from in pair[0].clone() {
                links.insert((from, pair[1].start + below(pair[1].len() as u32)));
                links.extend(
                    pair[1]
                        .clone()
                        .filter(|_| below(2) == 0)
                        .map(|to| (from, to)),
                );
            }
            for to in pair[1].clone() {
                links.insert((pair[0].start + below(pair[0].len() as u32), to));
            }
        }
        let links: Vec<_> = links.into_iter().collect();
        most = most.max(names_every_path(switches, &links));
    }
    assert!(most > 20, "the largest has {most} paths");
}
