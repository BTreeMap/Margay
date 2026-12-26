//! a buffer shared by the queues of a switch, dynamic thresholds and PFC, against arithmetic

mod common;

use common::Both;
use margay::kernel::{Duration, Time};
use margay::model::{
    Alpha, Arrivals, Buffer, Built, Counters, Device, Flow, HostId, Link, Loss, Network, OpenLoop,
    Pfc, Queue, Record, Speed, SwitchId, Xoff,
};

/// 800 Gb/s, 2 m
const LINK: Link = Link {
    speed: Speed::gbps(800),
    preamble: 8,
    ifg: 12,
    delay: Duration::from_ns(10),
    loss: Loss::None,
};
const LATENCY: Duration = Duration::from_ns(250);
/// bytes of a full packet, and of its payload
const PACKET: u64 = 1_000;
const PAYLOAD: u64 = 936;
/// from one packet's first bit to the next packet's
const SLOT: Duration = Duration::from_ps(10 * 1_020);
/// one packet from host to host through the switch
const ACROSS: Duration = Duration::from_ps(2 * 10 * 1_008 + 2 * 10_000 + 250_000);
const QUEUES: [Queue; 2] = [Queue::new(1 << 40); 2];

struct Ran {
    run: Both<Device<OpenLoop>>,
    built: Built<OpenLoop>,
    /// when each flow had arrived in full
    done: Vec<Time>,
}

/// hosts on one switch with this buffer. each `(from, to, packets)` is a flow from time zero
fn run(hosts: u32, buffer: Buffer, flows: &[(u32, u32, u64)], until: Time) -> Ran {
    let mut network = Network::new(1);
    network.buffer(buffer);
    let switch = network.switch(LATENCY);
    for _ in 0..hosts {
        let host = OpenLoop::new(PACKET as u32, 64, 1, false);
        let queues = (&QUEUES[..], &QUEUES[..]);
        network.host(switch, LINK, queues, host, Arrivals).unwrap();
    }
    for (id, (from, to, packets)) in (0..).zip(flows) {
        let flow = Flow {
            dst: HostId(*to),
            id,
            size: packets * PAYLOAD,
        };
        network.start(Time::ZERO, HostId(*from), flow).unwrap();
    }
    let mut built = network.build().unwrap();
    let inputs = std::mem::take(&mut built.inputs);
    let mut run = Both::with_checksum(inputs);
    let mut trace = Vec::new();
    run.run(until, &mut trace).unwrap();
    let ended = |(time, _, record): &(Time, _, Record<_>)| match record {
        Record::Transport(_) => Some(*time),
        _ => None,
    };
    let done = trace.iter().filter_map(ended).collect();
    Ran { run, built, done }
}

impl Ran {
    fn port(&self, port: u32) -> (Counters, u64) {
        let switch = self.run.node(self.built.switches[SwitchId(0).0 as usize]);
        let port = &switch.switch().unwrap().ports()[port as usize];
        (port.counters(), port.queue_length())
    }

    fn peak(&self) -> u64 {
        let switch = self.run.node(self.built.switches[0]);
        switch.switch().unwrap().buffer_peak().unwrap()
    }

    fn pauses(&self, host: usize) -> u64 {
        let host = self.run.node(self.built.hosts[host]).host().unwrap();
        host.port(0).counters().pauses
    }
}

/// `k` ports, each offered twice what it sends, settle at `alpha B / (1 + k alpha)` bytes
/// each (Choudhury and Hahne, 1998)
#[test]
fn congested_queues_share_a_buffer_by_dynamic_thresholds() {
    let size = 1_000_000;
    for (alpha, share) in [(Alpha(1, 1), 1.0), (Alpha(1, 4), 0.25), (Alpha(8, 1), 8.0)] {
        for k in [1u32, 2, 4] {
            let buffer = Buffer {
                size,
                alpha: Some(alpha),
                pfc: None,
            };
            // hosts 0..k receive, two of the rest send to each
            let flows: Vec<_> = (0..k)
                .flat_map(|to| [(k + 2 * to, to, 9_999), (k + 2 * to + 1, to, 9_999)])
                .collect();
            let ran = run(3 * k, buffer, &flows, Time::ZERO + Duration::from_us(90));
            let want = share * size as f64 / (1.0 + f64::from(k) * share);
            for port in 0..k {
                let (counters, queued) = ran.port(port);
                assert!(counters.dropped > 0, "{alpha:?}, {k} ports");
                // one packet more or less at every port moves the threshold by alpha k packets
                let step = 2.0 + f64::from(k) * share;
                let off = (queued as f64 - want).abs() / PACKET as f64;
                assert!(off <= step, "{alpha:?}, {k} ports: {queued}, want {want}");
            }
        }
    }
}

/// two hosts send to one. nothing is lost, the receiver's link never idles, and a port
/// holds at most `xoff` and what comes before the pause has taken effect: the pause frame
/// and its cable, the packet the host is sending then, that cable and the switch's latency
#[test]
fn a_pause_keeps_what_an_ingress_port_holds_within_its_headroom() {
    let (xoff, each) = (100 * PACKET, 2_000);
    let buffer = Buffer {
        size: 1 << 20,
        alpha: None,
        pfc: Some(Pfc {
            classes: 1 << 1,
            xoff: Xoff::Bytes(xoff),
            resume: 10 * PACKET,
        }),
    };
    let ran = run(3, buffer, &[(1, 0, each), (2, 0, each)], Time::MAX);
    let (counters, _) = ran.port(0);
    assert_eq!((counters.packets, counters.dropped), (2 * each, 0));
    assert_eq!(ran.done.len(), 2);
    let last = Time::ZERO + ACROSS + SLOT.times(2 * each - 1);
    assert_eq!(ran.done[1], last, "the link to the receiver was idle");
    // 72 bytes of pause, two cables, the latency, and a packet that had just begun
    let feedback = 720 + 2 * 10_000 + 250_000 + 10 * 1_020;
    let headroom = PACKET * (feedback as u64).div_ceil(SLOT.as_ps());
    assert!(ran.peak() <= 2 * (xoff + headroom), "{} bytes", ran.peak());
    assert!(ran.peak() > 2 * xoff);
    assert!(ran.pauses(1) > 1 && ran.pauses(2) > 1);
    assert_eq!(ran.pauses(0), 0);
}

/// PFC stops a class, not a flow: what a paused host sends elsewhere waits as well, though
/// its own path is empty. without PFC it does not wait, and the congested flows lose packets
#[test]
fn a_pause_stops_flows_that_meet_no_congestion() {
    let buffer = |pfc| Buffer {
        size: 200 * PACKET,
        alpha: None,
        pfc,
    };
    let pfc = Pfc {
        classes: 1 << 1,
        xoff: Xoff::Free(Alpha(1, 8)),
        resume: 2 * PACKET,
    };
    // host 1 and 2 send to 0. host 1 sends to 3 after that
    let flows = [(1, 0, 3_000), (2, 0, 3_000), (1, 3, 100)];
    let lossless = run(4, buffer(Some(pfc)), &flows, Time::MAX);
    assert_eq!(lossless.port(0).0.dropped, 0);
    let lossy = run(4, buffer(None), &flows, Time::MAX);
    assert!(lossy.port(0).0.dropped > 0);
    // host 1 is done with both flows after 3,100 slots, as if it were alone
    let alone = Time::ZERO + ACROSS + SLOT.times(3_100 - 1);
    assert_eq!(lossy.done[0], alone);
    assert!(lossless.done.iter().max() > Some(&(Time::ZERO + SLOT.times(5_900))));
}

/// a dynamic `xoff` falls as the buffer fills: with `n` ingress ports held at it, each holds
/// about `alpha B / (1 + n alpha)`
#[test]
fn ingress_ports_share_a_buffer_by_dynamic_xoff() {
    let size = 2_000_000u64;
    for senders in [2u32, 4, 8] {
        let buffer = Buffer {
            size,
            alpha: None,
            pfc: Some(Pfc {
                classes: 1 << 1,
                xoff: Xoff::Free(Alpha(1, 8)),
                resume: 0,
            }),
        };
        let flows: Vec<_> = (1..=senders).map(|from| (from, 0, 9_999)).collect();
        let ran = run(
            senders + 1,
            buffer,
            &flows,
            Time::ZERO + Duration::from_us(80),
        );
        let (counters, queued) = ran.port(0);
        assert_eq!(counters.dropped, 0);
        let n = f64::from(senders);
        let want = n * 0.125 * size as f64 / (1.0 + n * 0.125);
        // each port runs over by what comes before its pause takes effect, 29 packets
        let above = queued as f64 - want;
        assert!(
            above.abs() <= n * 29.0 * PACKET as f64,
            "{senders}: {queued}, want {want}"
        );
    }
}
