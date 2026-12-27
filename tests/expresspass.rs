//! ExpressPass against arithmetic

mod common;

use common::Both;
use margay::kernel::{Duration, Time};
use margay::model::expresspass::{Config, Done};
use margay::model::presets::ns2_xpass_f4e38bc::{expresspass, queues};
use margay::model::{ExpressPass, Flow, Link, Loss, Network, Queue, Random, Record, Speed};

const LINK: Link = Link::new(Speed::gbps(10), Duration::from_us(1));
const EXPRESSPASS: Config = expresspass(LINK.speed);
const QUEUES: [Queue; 2] = queues(LINK.speed);

/// flows from hosts of their own to one host over one switch, as (at, bytes): when each has
/// arrived, and the packets lost of 1,000 bytes and more
fn run(config: Config, queues: &[Queue], flows: &[(Time, u64)]) -> (Vec<Option<Time>>, usize) {
    let mut network = Network::new(1);
    let switch = network.switch(Duration::ZERO);
    // of a host: it paces the credits of all its flows
    let own = [QUEUES[0], Queue::new(u64::MAX)];
    let mut host = |number| {
        let transport = ExpressPass::new(config, Random::new(1, number, 0));
        network.host(switch, LINK, (queues, &own), transport, ())
    };
    let dst = host(0).unwrap();
    let senders: Vec<_> = (1..).zip(flows).map(|(number, _)| host(number)).collect();
    for ((id, from), (at, size)) in (0..).zip(senders).zip(flows.iter().copied()) {
        let flow = Flow { dst, id, size };
        network.start(at, from.unwrap(), flow).unwrap();
    }
    let (inputs, _) = network.build().unwrap();
    let mut trace = Vec::new();
    let mut run = Both::with_checksum(inputs);
    run.run(Time::ZERO + Duration::from_s(1), &mut trace)
        .unwrap();
    assert_eq!(run.next_event(), None);
    let (mut done, mut lost) = (vec![None; flows.len()], 0);
    for (time, _, record) in trace {
        match record {
            Record::Transport(Done { flow, size, .. }) => {
                assert_eq!(size, flows[flow as usize].1);
                assert_eq!(done[flow as usize].replace(time), None);
            }
            Record::Loss(Loss::Dropped { bytes, .. }) if bytes >= 1_000 => lost += 1,
            _ => {}
        }
    }
    (done, lost)
}

/// credits at the rate of the link from the first on, all of one size and evenly spaced: a
/// request, a credit, and then a packet every 84 + 1,538 bytes
#[test]
fn a_flow_alone_goes_at_the_rate_of_its_credits() {
    let config = Config {
        credit_spread: 0,
        alpha: 1.0,
        alpha_packets: 1,
        jitter: 0.0,
        ..EXPRESSPASS
    };
    let time = |bytes| LINK.speed.time(bytes);
    // over two links
    let way = |bytes| (time(bytes) + LINK.delay) * 2;
    for size in [1, 6, 7, 1_460, 1_461, 14_600, 100_000, 5_000_000] {
        let packets = u64::div_ceil(size, 1_460);
        let last = (size - (packets - 1) * 1_460 + 78).max(84);
        let credits = time(84 + 1_538) * (packets - 1);
        // a short packet at the end waits at the switch for the one before it
        let waits = if packets > 1 { 1_538 - last } else { 0 };
        let waits = time(waits.saturating_sub(84));
        let arrives = Time::ZERO + way(84) * 2 + credits + way(last) + waits;
        let (done, lost) = run(config, &QUEUES, &[(Time::ZERO, size)]);
        assert_eq!((done, lost), (vec![Some(arrives)], 0), "{size} bytes");
    }
}

/// 100 hosts begin at once, each at half the rate of the link. the queue holds 6 packets, and
/// none is lost: the switch has dropped the credits. the link is busy until the last flows end
#[test]
fn an_incast_loses_credits_and_no_data() {
    let queues = [QUEUES[0], Queue::new(6 * 1_538)];
    let flows = [(Time::ZERO, 146_000); 100];
    let (done, lost) = run(EXPRESSPASS, &queues, &flows);
    assert_eq!(lost, 0);
    let last = done.into_iter().map(Option::unwrap).max().unwrap();
    let least = LINK.speed.time((84 + 1_538) * 100 * 100);
    let took = (last - Time::ZERO).as_ps() as f64 / least.as_ps() as f64;
    assert!((1.0..1.1).contains(&took), "{took}");
}
