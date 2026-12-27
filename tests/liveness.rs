//! every transport that sends again what is lost, between hosts whose links lose packets both
//! ways and whose cables are cut for a time: each flow ends, its receiver hears of it once, and
//! then nothing is left to happen

mod common;

use common::Both;
use margay::kernel::{Duration, Time};
use margay::model::expresspass;
use margay::model::presets::{
    bbr_2016, bfc_2022, bolt_2023, draft_ietf_ccwg_bbr_07, hpcc_2019, linux_6_18, low_2000,
    ns2_xpass_f4e38bc as ns2_xpass, ns3_datacenter_4dd55d8 as ns3, ue_1_1,
    uet_htsim_65ea315 as htsim,
};
use margay::model::program::{self, telemetry::Telemetry};
use margay::model::roce::control::RateControl;
use margay::model::roce::{self, dcqcn, dctcp, hpcc, powertcp, timely};
use margay::model::tcp::{self, Algorithm, CongestionControl, Recovery, Tcp};
use margay::model::uet::{self, Uet};
use margay::model::{
    Application, ExpressPass, Flow, Host, HostId, Link, LossModel, Network, Program, Queue, Random,
    Rate, Record, Roce, Speed, Transport, Trimming,
};
use std::collections::BTreeMap;
use std::convert::Infallible;
use std::fmt::Debug;

const HOSTS: u32 = 4;
const FLOWS: u32 = 24;

/// writes down what its host is told of a flow
#[derive(Clone, Copy)]
struct Listener;

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
enum Heard {
    Sent(u32),
    Received(u32),
}

impl Application for Listener {
    type Timer = Infallible;
    type Input = Flow;
    type Record = Heard;

    fn input<H: Host<Listener>>(&mut self, flow: Flow, host: &mut H) {
        host.start(flow);
    }

    fn timer<H: Host<Listener>>(&mut self, timer: Infallible, _: &mut H) {
        match timer {}
    }

    fn sent<H: Host<Listener>>(&mut self, flow: Flow, host: &mut H) {
        host.record(|| Heard::Sent(flow.id));
    }

    fn received<H: Host<Listener>>(&mut self, _: HostId, id: u32, host: &mut H) {
        host.record(|| Heard::Received(id));
    }
}

/// what one case is made of
#[derive(Clone, Copy, Debug)]
struct Case {
    seed: u64,
    link: Link,
    /// of a full packet of 4 KB and its answer, with nothing queued
    base_rtt: Duration,
    /// bytes a queue holds
    queue: u64,
}

impl Case {
    fn draw(seed: u64) -> Case {
        let mut dice = Random::new(seed, 0, 0);
        let mut pick = |from: [u64; 3]| from[dice.below(3) as usize];
        // cables of 4 m to 2 km, and from no loss to one packet in ten
        let delay = Duration::from_ns(pick([20, 500, 10_000]));
        let speed = Speed::gbps(pick([10, 100, 400]));
        let loss = LossModel::Bernoulli((pick([0, 20, 100]) << 32).div_euclid(1_000) as u32);
        Case {
            seed,
            link: Link {
                loss,
                ..Link::new(speed, delay)
            },
            base_rtt: delay * 4 + speed.time(2 * (4_150 + 64)),
            queue: pick([12_000, 60_000, 1 << 30]),
        }
    }

    /// flows of a byte to 300 kB, many of them small, all within 200 us. some hosts start
    /// several at once
    fn check<T, S>(self, name: &str, program: S, queues: &[Queue], transport: impl Fn(u32) -> T)
    where
        T: Transport<Header: Send, Timer: Send> + Clone + Send,
        T: Transport<Record: Copy + PartialEq + Debug + Send>,
        S: Program<T::Header, Shim = (), Message = Infallible, Timer = Infallible> + Send,
        S: Program<T::Header, Input = Infallible, Record = Infallible, Egress: Send>,
    {
        let mut network = Network::with_program(self.seed, program);
        let switch = network.switch(Duration::ZERO);
        let own = vec![Queue::new(1 << 30); queues.len()];
        for number in 0..HOSTS {
            let queues = (queues, &own[..]);
            (network.host(switch, self.link, queues, transport(number), Listener)).unwrap();
        }
        let mut dice = Random::new(self.seed, 0, 1);
        // of every second case, each for up to 100 us
        for _ in 0..6 * (self.seed % 2) {
            let mut us = |most| Duration::from_us(dice.below(most));
            let from = Time::ZERO + us(300);
            let until = from + us(100);
            let host = HostId(dice.below(HOSTS.into()) as u32);
            network.cable_down(from, (host, 0), until).unwrap();
        }
        let mut want = BTreeMap::new();
        let mut starts: Vec<u64> = (0..FLOWS).map(|_| 20 * dice.below(10)).collect();
        starts.sort_unstable();
        for (id, us) in (0..).zip(starts) {
            let from = dice.below(HOSTS.into()) as u32;
            let to = (from + 1 + dice.below(u64::from(HOSTS) - 1) as u32) % HOSTS;
            let size = match dice.below(4) {
                0 => 1 + dice.below(100),
                1 => 1 + dice.below(5_000),
                2 => 1 + dice.below(40_000),
                _ => 1 + dice.below(300_000),
            };
            let at = Time::ZERO + Duration::from_us(us);
            let dst = HostId(to);
            network
                .start(at, HostId(from), Flow { dst, id, size })
                .unwrap();
            want.insert(Heard::Sent(id), 1);
            want.insert(Heard::Received(id), 1);
        }
        let (inputs, _) = network.build().unwrap();
        let mut run = Both::with_checksum(inputs);
        let mut trace = Vec::new();
        // a flow that never ends has a timer that goes on
        let mut until = Time::ZERO + Duration::from_ms(1);
        while run.next_event().is_some() && run.events() < 2_000_000 {
            run.run(until, &mut trace).unwrap();
            until = until + (until - Time::ZERO);
        }
        let mut heard = BTreeMap::new();
        for (_, _, record) in &trace {
            if let Record::App(what) = record {
                *heard.entry(*what).or_insert(0) += 1;
            }
        }
        assert_eq!(heard, want, "{name}, {self:?}");
        assert_eq!(run.next_event(), None, "{name} goes on, {self:?}");
    }
}

fn tcp<C: CongestionControl + Send>(name: &str, config: tcp::Config, control: &C) {
    for case in (0..12).map(Case::draw) {
        let config = tcp::Config {
            min_rto: Duration::from_ms(1),
            delayed_ack: config.delayed_ack.map(|_| Duration::from_us(100)),
            ..config
        };
        case.check(name, (), &[Queue::new(case.queue)], |_| {
            Tcp::new(config, control.clone())
        });
    }
}

#[test]
fn tcp_ends_every_flow() {
    let recoveries = [Recovery::NewReno, Recovery::Rack, Recovery::Timeout];
    for recovery in recoveries {
        let config = tcp::Config {
            recovery,
            ..linux_6_18::TCP
        };
        tcp("Reno", config, &linux_6_18::RENO);
        let bare = tcp::Config::new(Duration::from_ms(1), None);
        let small = tcp::Config {
            recovery,
            receive_window: Some(3),
            limited_transmit: true,
            max_burst: Some(2),
            ..bare
        };
        tcp("a small window", small, &Algorithm::RENO);
        let cubic = margay::model::presets::rfc_9438::CUBIC;
        let kept = tcp::Config {
            recovery,
            persistent_connections: true,
            ..linux_6_18::TCP_DCTCP
        };
        tcp("CUBIC with DCTCP", kept, &cubic);
    }
    tcp("Vegas", low_2000::TCP, &low_2000::VEGAS);
    tcp("BBR", bbr_2016::TCP, &bbr_2016::bbr(1));
    tcp("BBRv3", bbr_2016::TCP, &draft_ietf_ccwg_bbr_07::bbr3(1));
}

fn roce<C, S>(name: &str, program: S, control: impl Fn(Rate, Duration) -> C)
where
    C: RateControl<Telemetry: Send> + Send,
    S: Program<roce::Header<C::Telemetry>, Shim = (), Message = Infallible, Egress: Send>,
    S: Program<roce::Header<C::Telemetry>, Timer = Infallible, Input = Infallible>,
    S: Program<roce::Header<C::Telemetry>, Record = Infallible> + Clone + Send,
{
    for case in (0..12).map(Case::draw) {
        let line = Rate(8_000_000_000_000 / case.link.speed.byte().as_ps());
        for ack_every in [1, 4_000] {
            let config = roce::Config {
                rto: Some(case.base_rtt * 4 + Duration::from_us(20)),
                nack_interval: case.base_rtt,
                ack_every,
                ..ns3::roce(48, 60, true)
            };
            let queues = [Queue::new(1 << 30), Queue::new(case.queue)];
            let control = control(line, case.base_rtt);
            case.check(name, program.clone(), &queues, |_| {
                Roce::new(config, control.clone())
            });
        }
    }
}

#[test]
fn rocev2_ends_every_flow() {
    roce("fixed rate", Telemetry, |line, _| {
        roce::control::FixedRate(line)
    });
    roce("DCQCN", Telemetry, |line, _| {
        dcqcn::Dcqcn::new(hpcc_2019::dcqcn(line))
    });
    roce("TIMELY", Telemetry, |line, _| {
        timely::Timely::new(hpcc_2019::timely(line))
    });
    roce("DCTCP", Telemetry, |line, rtt| {
        dctcp::Dctcp::new(hpcc_2019::dctcp(line, rtt))
    });
    roce("HPCC", Telemetry, |line, rtt| {
        hpcc::Hpcc::new(hpcc_2019::hpcc(line, rtt))
    });
    let switch = program::bolt::Bolt::new(bolt_2023::switch(1_048));
    roce("Bolt", switch, |line_rate, base_rtt| {
        let config = roce::bolt::Config {
            line_rate,
            mss: 1_000,
            ..bolt_2023::bolt(bolt_2023::SPEED, base_rtt, 1_048)
        };
        roce::bolt::Bolt::new(config)
    });
    roce("PowerTCP", Telemetry, |line, base_rtt| {
        let config = powertcp::Config {
            base_rtt,
            ..ns3::powertcp(line)
        };
        powertcp::PowerTcp::new(config)
    });
}

/// 3 queues for the flows, which often share one
#[test]
fn bfc_ends_every_flow() {
    for case in (0..24).map(Case::draw) {
        let config = roce::Config {
            rto: Some(case.base_rtt * 4 + Duration::from_us(20)),
            nack_interval: case.base_rtt,
            classes: 3,
            ..ns3::roce(48, 60, true)
        };
        let switch = program::bfc::Config {
            threshold: case.base_rtt,
            pause_single: case.seed % 3 == 0,
            ..bfc_2022::SWITCH
        };
        let mut queues = [Queue::new(case.queue); 4];
        queues[0].size = 1 << 30;
        let line = Rate::of(case.link.speed);
        case.check("BFC", program::bfc::Bfc::new(switch), &queues, |_| {
            Roce::new(config, roce::control::FixedRate(line))
        });
    }
}

fn uet(name: &str, change: impl Fn(uet::Config, &Case) -> uet::Config) {
    for case in (0..12).map(Case::draw) {
        for trimming in [true, false] {
            let speed = case.link.speed;
            let config = htsim::uet(speed, case.base_rtt, 12_000, trimming);
            let config = change(config, &case);
            let trims = Trimming {
                bytes: htsim::HEADER,
                class: 0,
                newest: true,
                last_hop: true,
            };
            let data = Queue {
                trimming: trimming.then_some(trims),
                ..Queue::new(case.queue)
            };
            let queues = [Queue::new(20_000), data];
            case.check(name, (), &queues, |number| {
                Uet::new(config, Random::new(case.seed, number, 2))
            });
        }
    }
}

#[test]
fn ultra_ethernet_ends_every_flow() {
    uet("NSCC", |config, _| config);
    uet("RCCC", |config, case| uet::Config {
        nscc: None,
        rccc: Some(htsim::rccc(case.link.speed, case.base_rtt)),
        ..config
    });
    uet("NSCC and RCCC", |config, case| uet::Config {
        rccc: Some(ue_1_1::rccc(case.link.speed, case.base_rtt, 4_150)),
        ..config
    });
    uet("NSCC, losses found early", |config, case| uet::Config {
        early_loss: Some(uet::EarlyLoss {
            reordering_window: case.base_rtt,
            tail_loss_time: case.base_rtt * 2,
        }),
        ..config
    });
}

#[test]
fn expresspass_ends_every_flow() {
    for case in (0..24).map(Case::draw) {
        let config = expresspass::Config {
            rto: case.base_rtt * 3,
            ..ns2_xpass::expresspass(case.link.speed)
        };
        let [credits, _] = ns2_xpass::queues(case.link.speed);
        let queues = [credits, Queue::new(case.queue)];
        case.check("ExpressPass", (), &queues, |number| {
            ExpressPass::new(config, Random::new(case.seed, number, 2))
        });
    }
}
