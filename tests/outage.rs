//! cables that are cut, against a list of when each is whole

mod common;

use common::Both;
use margay::kernel::{Duration, Time};
use margay::model::presets::ieee_802_3dj_2026::ethernet;
use margay::model::presets::ue_1_1;
use margay::model::{
    Alpha, Buffer, CreditLimit, Device, Flow, HostId, Link, Network, OpenLoop, Pfc, Queue, Random,
    Record, SwitchId, Xoff,
};
use std::collections::BTreeSet;

/// 800 Gb/s
const LINK: Link = ethernet(800, CABLE);
const CABLE: Duration = Duration::from_ns(10);
const LATENCY: Duration = Duration::from_ns(250);
/// a packet of 1,000 bytes, 936 of them payload, and from one to the next
const PAYLOAD: u64 = 936;
const WIRE: Duration = Duration::from_ps(10 * 1_008);
const SLOT: Duration = Duration::from_ps(10 * 1_020);
const QUEUES: [Queue; 2] = [Queue::new(1 << 30); 2];

fn host(network: &mut Network<OpenLoop>, at: SwitchId) -> HostId {
    let transport = OpenLoop::new(1_000, 64, 1, false);
    let host = network.host(at, LINK, (&QUEUES, &QUEUES), transport, ());
    host.unwrap()
}

/// two hosts, each on a switch of its own. cables and switches fail at random and together.
/// every packet is alone, and arrives if each cable is whole as it starts on it
#[test]
fn a_cable_is_whole_once_every_cut_of_it_has_ended() {
    let us = |time| Duration::from_us(time).as_ps();
    for seed in 0..100 {
        let mut dice = Random::new(seed, 0, 7);
        let mut network = Network::new(seed);
        let switches = [(); 2].map(|()| network.switch(LATENCY));
        (network.link(switches[0], switches[1], LINK, &QUEUES)).unwrap();
        let hosts = switches.map(|switch| host(&mut network, switch));
        // cable, from, until. cable 1 is the one between the switches
        let mut cuts: Vec<(usize, u64, u64)> = Vec::new();
        for _ in 0..12 {
            let from = dice.below(us(300));
            let until = from + dice.below(us(30));
            let (time, end) = (Time::from_ps(from), Time::from_ps(until));
            let cables: &[usize] = match dice.below(5) as usize {
                0 => network
                    .cable_down(time, (hosts[0], 0), end)
                    .map(|()| &[0][..]),
                1 => network
                    .cable_down(time, (switches[0], 0), end)
                    .map(|()| &[1][..]),
                2 => network
                    .cable_down(time, (switches[1], 1), end)
                    .map(|()| &[2][..]),
                3 => network
                    .switch_down(time, switches[0], end)
                    .map(|()| &[0, 1][..]),
                _ => network
                    .switch_down(time, switches[1], end)
                    .map(|()| &[1, 2][..]),
            }
            .unwrap();
            cuts.extend(cables.iter().map(|cable| (*cable, from, until)));
        }
        let whole = |cable: usize, time: Time| {
            let time = time.as_ps();
            let cut = |(at, from, until): &(usize, u64, u64)| {
                *at == cable && *from <= time && time < *until
            };
            !cuts.iter().any(cut)
        };
        let hop = WIRE + CABLE + LATENCY;
        let mut want = BTreeSet::new();
        for id in 0..350 {
            let at = Time::ZERO + Duration::from_us(id.into());
            let flow = Flow {
                dst: hosts[1],
                id,
                size: PAYLOAD,
            };
            network.start(at, hosts[0], flow).unwrap();
            if (0..3).all(|cable| whole(cable, at + hop * cable as u64)) {
                want.insert(id);
            }
        }
        assert!(
            (50..300).contains(&want.len()),
            "seed {seed}: {}",
            want.len()
        );
        let mut run = Both::with_checksum(network.build().unwrap().0);
        let mut trace = Vec::new();
        run.run(Time::MAX, &mut trace).unwrap();
        let mut arrived = BTreeSet::new();
        for (_, _, record) in trace {
            if let Record::Transport(done) = record {
                assert_eq!(done.fct, hop * 3 - LATENCY);
                arrived.insert(done.flow);
            }
        }
        assert_eq!(arrived, want, "seed {seed}: {cuts:?}");
    }
}

/// two hosts fill the link of a third, in a class that is lossless by PFC or by credits. the
/// cable of one is cut at some moment, paused or not, and is whole again once the buffer is
/// empty. what the host starts after that arrives
#[test]
fn a_lossless_class_goes_on_after_a_cut() {
    let xoff = 100_000;
    let pfc = Pfc {
        classes: 1 << 1,
        xoff: Xoff::Bytes(xoff),
        resume: xoff,
    };
    let cbfc = ue_1_1::cbfc(1 << 1, 64, CreditLimit::PerClass(1_000));
    for (pfc, cbfc) in [(Some(pfc), None), (None, Some(cbfc))] {
        for moment in 0..40 {
            let mut network = Network::new(1);
            network.buffer(Buffer {
                pfc,
                cbfc,
                alpha: Some(Alpha(1, 1)),
                ..Buffer::new(1 << 20)
            });
            let switch = network.switch(LATENCY);
            let hosts = [(); 3].map(|()| host(&mut network, switch));
            let mut start = |at, from: usize, id, packets| {
                let flow = Flow {
                    dst: hosts[0],
                    id,
                    size: packets * PAYLOAD,
                };
                network.start(at, hosts[from], flow).unwrap();
            };
            let after = Time::ZERO + Duration::from_us(50);
            start(Time::ZERO, 1, 0, 1_000);
            start(Time::ZERO, 2, 0, 1_000);
            start(after, 1, 1, 100);
            let cut = Time::ZERO + Duration::from_ns(5_000 + 137 * moment);
            network
                .cable_down(cut, (hosts[1], 0), cut + Duration::from_us(30))
                .unwrap();
            let (inputs, nodes) = network.build().unwrap();
            let mut run = Both::with_checksum(inputs);
            let mut trace = Vec::new();
            run.run(Time::MAX, &mut trace).unwrap();
            let done = trace.iter().filter_map(|(_, _, record)| match record {
                Record::Transport(done) => Some((done.src, done.flow, done.fct)),
                _ => None,
            });
            let alone = (LATENCY + CABLE * 2) + WIRE * 2 + SLOT * 99;
            let last = done.last().unwrap();
            assert_eq!(last, (hosts[1], 1, alone), "cut at {cut:?}");
            let device: &Device<OpenLoop> = run.node(nodes.switches[0][0]);
            assert_eq!(device.port(0).queue_length(), 0);
        }
    }
}
