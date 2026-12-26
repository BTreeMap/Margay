//! RoCEv2 against arithmetic: pacing, go-back-N, PFC beneath it, and what each congestion
//! control settles at

mod common;

use common::Both;
use margay::kernel::{Duration, Time};
use margay::model::Rate;
use margay::model::presets::ns3_datacenter_4dd55d8 as preset;
use margay::model::program::telemetry::Telemetry;
use margay::model::roce::control::{Feedback, FixedRate, RateControl};
use margay::model::roce::{Config, Record, dcqcn, dctcp, hpcc, powertcp};
use margay::model::{
    self, Alpha, Buffer, Device, Flow, HostId, Link, LossModel, Network, Pfc, Queue, Roce, Speed,
    Xoff,
};
use std::num::NonZeroU64;

/// 100 Gb/s, 1 us, no preamble and no gap
const LINK: Link = Link {
    speed: Speed::gbps(100),
    preamble: 0,
    ifg: 0,
    delay: Duration::from_us(1),
    loss: LossModel::None,
};
const LINE: Rate = Rate::gbps(100);
/// 1,000 bytes of payload in 1,048, which take 83.84 ns, and an ACK of 60
const CONFIG: Config = preset::roce(48, 60, false);
const PACKET: Duration = Duration::from_ps(1_048 * 80);
const ACK: Duration = Duration::from_ps(60 * 80);
/// a packet to the receiver and its ACK back, through one switch
const RTT: Duration = Duration::from_ps(2 * (1_048 + 60) * 80 + 4_000_000);

struct Ran<C: RateControl> {
    run: Both<Device<Roce<C>, (), Telemetry>>,
    hosts: Vec<margay::kernel::NodeId>,
    trace: Vec<(Time, Record)>,
}

/// senders 1.. to host 0 on one switch, `(start, bytes)` each. `lossy`: the link from the
/// first sender
fn run<C: RateControl + Send>(
    (config, control): (Config, C),
    flows: &[(Duration, u64)],
    (queue, buffer, lossy): (Queue, Option<Buffer>, LossModel),
    until: Time,
) -> Ran<C>
where
    C::Telemetry: Send,
{
    let mut network = Network::with_program(1, Telemetry);
    if let Some(buffer) = buffer {
        network.buffer(buffer);
    }
    let switch = network.switch(Duration::ZERO);
    let queues = [queue; 2];
    for host in 0..=flows.len() {
        let from = Link {
            loss: if host == 1 { lossy } else { LossModel::None },
            ..LINK
        };
        let transport = Roce::new(config, control.clone());
        let links = [LINK, from];
        (network.host(switch, links, (&queues, &queues), transport, ())).unwrap();
    }
    for (host, (start, size)) in (1..).zip(flows) {
        let flow = Flow {
            dst: HostId(0),
            id: 0,
            size: *size,
        };
        network
            .start(Time::ZERO + *start, HostId(host), flow)
            .unwrap();
    }
    let (inputs, nodes) = network.build().unwrap();
    let mut run = Both::with_checksum(inputs);
    let mut trace = Vec::new();
    run.run(until, &mut trace).unwrap();
    let transport = |(time, _, record): (Time, _, model::Record<Record, _, _>)| match record {
        model::Record::Transport(record) => Some((time, record)),
        _ => None,
    };
    Ran {
        run,
        hosts: nodes.hosts,
        trace: trace.into_iter().filter_map(transport).collect(),
    }
}

impl<C: RateControl + Send> Ran<C>
where
    C::Telemetry: Send,
{
    fn done(&self) -> Vec<Duration> {
        let done = |(_, record): &(Time, Record)| match record {
            Record::Done { fct, .. } => Some(*fct),
            Record::WentBack { .. } => None,
        };
        self.trace.iter().filter_map(done).collect()
    }

    fn went_back(&self) -> usize {
        self.trace.len() - self.done().len()
    }

    /// what the switch sent to the receiver, and what waits there: packets, bytes, bytes
    fn receiver(&self) -> (u64, u64, u64) {
        let port = self.run.node(margay::kernel::NodeId(0)).port(0);
        (
            port.counters().packets,
            port.counters().bytes,
            port.queue_length(),
        )
    }

    fn sender(&self, host: usize) -> &Roce<C> {
        self.run.node(self.hosts[host]).host().unwrap().transport()
    }
}

const ROOMY: (Queue, Option<Buffer>, LossModel) = (Queue::new(1 << 40), None, LossModel::None);

/// at line rate packets leave back to back, at a quarter of it one in four
#[test]
fn a_flow_is_paced_at_its_rate() {
    for (rate, gap) in [(LINE, 1), (Rate::gbps(25), 4)] {
        let ran = run(
            (CONFIG, FixedRate(rate)),
            &[(Duration::ZERO, 100_000)],
            ROOMY,
            Time::MAX,
        );
        assert_eq!(ran.done(), [PACKET.times(99 * gap) + RTT]);
    }
}

/// one packet in 50 is lost. after a loss the receiver answers the next packet with a NACK,
/// which is back at the sender a round trip after that packet left: until then packets are
/// sent in vain, and all of them again
#[test]
fn a_loss_sends_a_flow_back() {
    let every = LossModel::Every(NonZeroU64::new(50).unwrap());
    let link = (Queue::new(1 << 40), None, every);
    let ran = run(
        (CONFIG, FixedRate(LINE)),
        &[(Duration::ZERO, 60_000)],
        link,
        Time::MAX,
    );
    assert_eq!(ran.went_back(), 1);
    // the 60 packets of the flow. packet 50 is lost, 51 to 60 come too soon, and 50 to 60
    // are sent again
    let (packets, ..) = ran.receiver();
    assert_eq!(packets, 49 + 10 + 11);
    // packet 51 left after 50 others
    let nack = PACKET.times(50) + RTT;
    assert_eq!(ran.done(), [nack + PACKET.times(10) + RTT]);
}

/// the last packet of a flow is lost: only the timeout finds out. it counts from when the
/// packet left, since the last ACK came before
#[test]
fn a_loss_at_the_end_waits_for_the_timeout() {
    let every = LossModel::Every(NonZeroU64::new(20).unwrap());
    let link = (Queue::new(1 << 40), None, every);
    let rto = Duration::from_us(50);
    let config = Config {
        rto: Some(rto),
        ..CONFIG
    };
    let ran = run(
        (config, FixedRate(LINE)),
        &[(Duration::ZERO, 20_000)],
        link,
        Time::MAX,
    );
    assert_eq!(ran.went_back(), 1);
    let last_ack = PACKET.times(18) + RTT;
    assert_eq!(ran.done(), [last_ack + rto + RTT]);
}

/// eight senders at line rate, a buffer of 1,900 packets for 8,000: PFC keeps every one
#[test]
fn a_lossless_class_loses_nothing() {
    let flows = [(Duration::ZERO, 1_000_000); 8];
    let buffer = |pfc| Buffer {
        size: 2_000_000,
        alpha: None,
        pfc,
    };
    let pfc = Pfc {
        classes: 1 << 1,
        xoff: Xoff::Free(Alpha(1, 16)),
        resume: 0,
    };
    let lossless = (ROOMY.0, Some(buffer(Some(pfc))), LossModel::None);
    let ran = run((CONFIG, FixedRate(LINE)), &flows, lossless, Time::MAX);
    assert_eq!((ran.went_back(), ran.done().len()), (0, 8));
    assert_eq!(ran.receiver().0, 8_000);
    let last = ran.done().into_iter().max().unwrap();
    assert_eq!(
        last,
        PACKET.times(8_000 - 1) + RTT,
        "the link to the receiver was idle"
    );
    let lossy = (ROOMY.0, Some(buffer(None)), LossModel::None);
    let ran = run(
        (CONFIG, FixedRate(LINE)),
        &flows,
        lossy,
        Time::ZERO + Duration::from_ms(1),
    );
    // seven flows lose their last packets, and there is no timeout to find out
    assert_eq!(ran.done().len(), 1);
}

/// one CNP, 1 us after the start, for a sender that looks every 4 us. alpha begins at 1 and
/// is updated every microsecond without another. the cut halves the rate by alpha as it is
/// then, and 900 us later the rate goes half the way back
#[test]
fn dcqcn_cuts_when_it_looks_and_recovers_by_its_timer() {
    let mut control = dcqcn::Dcqcn::new(preset::dcqcn(LINE));
    let us = |us| Time::ZERO + Duration::from_us(us);
    let feedback = |now, marked| Feedback {
        now,
        acknowledged: 1_000,
        next: 100_000,
        marked,
        rtt: RTT,
        telemetry: &(),
    };
    control.on_ack(&feedback(us(1), true));
    assert_eq!(control.rate(us(4)), LINE);
    let alpha = (1.0f64 - 1.0 / 256.0).powi(4);
    let cut = 100e9 * (1.0 - alpha / 2.0);
    let near = |rate: Rate, want: f64| (rate.0 as f64 - want).abs() < 10.0;
    assert!(
        near(control.rate(us(5)), cut),
        "{:?} {cut}",
        control.rate(us(5))
    );
    assert!((control.alpha() - alpha).abs() < 1e-12);
    assert!(near(control.rate(us(904)), cut));
    assert!(near(control.rate(us(905)), (cut + 100e9) / 2.0));
}

/// the paper's sender cuts as a CNP comes and takes no second one for 50 us
#[test]
fn dcqcn_of_the_paper_cuts_as_a_cnp_comes() {
    let config = dcqcn::Config {
        gain: 1.0 / 16.0,
        alpha_interval: Duration::from_us(55),
        cut: dcqcn::Cut::OnCnp(Duration::from_us(50)),
        clamp_target: true,
        increase_timer: Duration::from_us(55),
        fast_recovery: 5,
        ..preset::dcqcn(LINE)
    };
    let mut control = dcqcn::Dcqcn::new(config);
    let us = |us| Time::ZERO + Duration::from_us(us);
    let marked = |now| Feedback {
        now,
        acknowledged: 1_000,
        next: 100_000,
        marked: true,
        rtt: RTT,
        telemetry: &(),
    };
    control.on_ack(&marked(us(1)));
    assert_eq!(control.rate(us(1)), Rate::gbps(50));
    control.on_ack(&marked(us(50)));
    assert_eq!(control.rate(us(50)), Rate::gbps(50));
    // fast recovery toward the target of 100 Gb/s
    assert_eq!(control.rate(us(56)), Rate::gbps(75));
    control.on_ack(&marked(us(60)));
    let alpha = 1.0 - 1.0 / 16.0;
    let want = 75e9 * (1.0 - alpha / 2.0);
    assert!((control.rate(us(60)).0 as f64 - want).abs() < 2.0);
}

/// HPCC holds the bottleneck at 95% and its queue near empty, and two flows share it
#[test]
fn hpcc_settles_at_its_utilization_without_a_queue() {
    let config = hpcc::Config {
        base_rtt: RTT,
        ..preset::hpcc(LINE)
    };
    let transport = (preset::roce(90, 88, true), hpcc::Hpcc::new(config));
    let flows = [(Duration::ZERO, 1 << 40), (Duration::from_us(300), 1 << 40)];
    let sent = |until| {
        let ran = run(
            transport.clone(),
            &flows,
            ROOMY,
            Time::ZERO + Duration::from_us(until),
        );
        let rates = [1, 2].map(|host| {
            let mut control = ran.sender(host).control(0).unwrap().clone();
            control.rate(Time::MAX).0 as f64 / 1e9
        });
        (ran.receiver(), rates)
    };
    let ((_, before, _), _) = sent(4_000);
    let ((_, after, queue), rates) = sent(5_000);
    let used = (after - before) as f64 * 8.0 / 1e-3 / 100e9;
    assert!((used - 0.95).abs() < 0.01, "{used}");
    assert!(queue < 10_000, "{queue}");
    assert!((rates[0] - rates[1]).abs() < 5.0, "{rates:?}");
}

/// PowerTCP fills the bottleneck, with a queue of a few packets
#[test]
fn powertcp_settles_near_full_with_a_short_queue() {
    let config = powertcp::Config {
        base_rtt: RTT,
        ..preset::powertcp(LINE)
    };
    let transport = (preset::roce(90, 88, true), powertcp::PowerTcp::new(config));
    let flows = [(Duration::ZERO, 1 << 40); 4];
    let sent = |until| {
        run(
            transport.clone(),
            &flows,
            ROOMY,
            Time::ZERO + Duration::from_us(until),
        )
        .receiver()
    };
    let ((_, before, _), (_, after, queue)) = (sent(2_000), sent(3_000));
    let used = (after - before) as f64 * 8.0 / 1e-3 / 100e9;
    assert!(used > 0.93, "{used}");
    assert!(queue < 20_000, "{queue}");
}

/// DCTCP as a rate keeps a queue around its threshold
#[test]
fn dctcp_keeps_its_queue_at_the_threshold() {
    let config = dctcp::Config {
        window_rtt: Some(RTT),
        ..preset::dctcp(LINE)
    };
    let transport = (CONFIG, dctcp::Dctcp::new(config));
    let marked = Queue {
        marking: Some(model::Marking {
            kmin: 60_000,
            kmax: 60_000,
            ..preset::marking(100)
        }),
        ..Queue::new(1 << 40)
    };
    let flows = [(Duration::ZERO, 1 << 40); 2];
    let ran = run(
        transport,
        &flows,
        (marked, None, LossModel::None),
        Time::ZERO + Duration::from_ms(10),
    );
    let (_, bytes, queue) = ran.receiver();
    assert!(bytes as f64 * 8.0 / 10e-3 / 100e9 > 0.95);
    assert!(queue < 120_000, "{queue}");
}

#[test]
fn an_ack_takes_its_bytes() {
    assert_eq!(RTT, PACKET.times(2) + ACK.times(2) + Duration::from_us(4));
}
