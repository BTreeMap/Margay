//! what switches say with a packet reaches both its ends: CSIG against arithmetic

mod common;

use common::Both;
use margay::kernel::{Duration, Time};
use margay::model::program::csig::{Csig, Measure};
use margay::model::tcp::{Ack, Cause, Config, CongestionControl, Tcp, Window};
use margay::model::{
    Arrivals, Ecn, Flow, HostId, Link, Loss, Network, Nic, Packet, Queue, Signal, Speed, Transport,
    Trimming,
};
use std::convert::Infallible;

/// 10 Gb/s: 125,000 bytes in 100 us
const LINK: Link = Link {
    speed: Speed::gbps(10),
    preamble: 0,
    ifg: 0,
    delay: Duration::from_us(1),
    loss: Loss::None,
};
const INTERVAL: Duration = Duration::from_us(100);
const ROOM: [Queue; 1] = [Queue::new(1 << 30)];

/// sends 1,000 bytes every `period`, answers what comes with 64, and keeps what it hears
#[derive(Clone)]
struct Paced {
    period: Duration,
    to: Option<HostId>,
    heard: Vec<(Time, Option<Signal>)>,
}

#[derive(Clone, Copy, Hash)]
enum Header {
    Question,
    Answer,
}

fn packet(nic: &impl Nic<Paced>, to: HostId, header: Header) -> Packet<Header> {
    Packet {
        dst: nic.directory().address(to, 0).unwrap(),
        src: nic.address(0),
        bytes: match header {
            Header::Question => 1_000,
            Header::Answer => 64,
        },
        entropy: 0,
        rank: 0,
        class: 0,
        ecn: Ecn::NotEct,
        trim: Trimming::Never,
        header,
    }
}

impl Transport for Paced {
    type Header = Header;
    type Timer = ();
    type Record = Infallible;

    fn start<N: Nic<Self>>(&mut self, flow: Flow, nic: &mut N) {
        self.to = Some(flow.dst);
        self.timer((), nic);
    }

    fn receive<N: Nic<Self>>(&mut self, _: u32, came: Packet<Header>, nic: &mut N) {
        self.heard.push((nic.now(), nic.signal()));
        if let Header::Question = came.header {
            let to = nic.directory().host(came.src).unwrap();
            let answer = packet(nic, to, Header::Answer);
            nic.reply(0, answer);
        }
    }

    fn timer<N: Nic<Self>>(&mut self, (): (), nic: &mut N) {
        if let Some(to) = self.to {
            let question = packet(nic, to, Header::Question);
            nic.send(0, question);
            nic.timer(self.period, ());
        }
    }
}

/// three switches in a row. host 0 sends to host 1 over both links between them, and hosts 2
/// and 3 cross one each. what hosts 0 to 3 hear once whole intervals have passed
fn heard(measure: Measure) -> Vec<Vec<Option<Signal>>> {
    let interval = INTERVAL;
    let mut network = Network::with_program(1, Csig { measure, interval });
    let switches = [(); 3].map(|()| network.switch(Duration::ZERO));
    network.link(switches[0], switches[1], LINK, &ROOM).unwrap();
    network.link(switches[1], switches[2], LINK, &ROOM).unwrap();
    // senders 0, 2 and 3: a packet every 10, 4 and 2 us
    for (at, period) in [(0, 10), (2, 1), (0, 4), (1, 2), (1, 1), (2, 1)] {
        let host = Paced {
            period: Duration::from_us(period),
            to: None,
            heard: Vec::new(),
        };
        network
            .host(switches[at], LINK, (&ROOM, &ROOM), host, Arrivals)
            .unwrap();
    }
    // apart, so that no packet meets another at a switch
    for (from, to, start) in [(0, 1, 100), (2, 4, 1_100), (3, 5, 900)] {
        let flow = Flow {
            dst: HostId(to),
            id: 0,
            size: 1,
        };
        let start = Time::ZERO + Duration::from_ns(start);
        network.start(start, HostId(from), flow).unwrap();
    }
    let built = network.build().unwrap();
    let mut run = Both::new(built.inputs);
    run.run(Time::ZERO + Duration::from_ms(1), &mut ()).unwrap();
    let from = Time::ZERO + INTERVAL * 3;
    let of = |host: &_| {
        let heard = &run.node(*host).host().unwrap().transport().heard;
        heard
            .iter()
            .filter(|(at, _)| *at > from)
            .map(|(_, said)| *said)
            .collect()
    };
    built.hosts[..4].iter().map(of).collect()
}

/// of 125,000 bytes the first link carries 10,000 and 25,000 in an interval, and the second
/// 10,000 and 50,000. host 0 hears of the second, whichever end it is, and host 2 of the
/// first. switch 1 has its port to switch 0 first
#[test]
fn both_ends_hear_the_worst_port_of_a_way() {
    for (measure, first, second) in [
        (Measure::Available, 900_000_000, 650_000_000),
        (Measure::AvailableShare, 72, 52),
    ] {
        let heard = heard(measure);
        let said = |value, switch, port| {
            Some(Signal {
                value,
                switch,
                port,
            })
        };
        for (host, expected) in [
            (0, said(second, 1, 1)),
            (1, said(second, 1, 1)),
            (2, said(first, 0, 0)),
            (3, said(second, 1, 1)),
        ] {
            assert!(heard[host].len() > 50, "{host}");
            let wrong = heard[host].iter().find(|said| **said != expected);
            assert_eq!(wrong, None, "host {host}, not {expected:?}");
        }
    }
}

/// keeps its window and the last thing it was told
#[derive(Clone)]
struct Told(Option<Signal>);

impl CongestionControl for Told {
    fn on_ack(&mut self, _: &mut Window, ack: &Ack) {
        self.0 = ack.signal;
    }

    fn reduce(&mut self, _: Cause, window: &Window, _: u64, _: u64) -> u64 {
        window.cwnd
    }
}

/// a TCP window that fills a link of 1 Gb/s behind links of 10: nothing is left there
#[test]
fn a_congestion_control_hears_where_its_way_is_full() {
    let program = Csig {
        measure: Measure::AvailableShare,
        interval: INTERVAL,
    };
    let mut network = Network::with_program(1, program);
    let switches = [(); 2].map(|()| network.switch(Duration::ZERO));
    let slow = Link {
        speed: Speed::gbps(1),
        ..LINK
    };
    network.link(switches[0], switches[1], slow, &ROOM).unwrap();
    let config = Config {
        initial_window: 100,
        ..Config::new(Duration::from_ms(100), None)
    };
    for switch in switches {
        let tcp = Tcp::new(config, Told(None));
        (network.host(switch, LINK, (&ROOM, &ROOM), tcp, Arrivals)).unwrap();
    }
    let flow = Flow {
        dst: HostId(1),
        id: 0,
        size: 1 << 30,
    };
    network.start(Time::ZERO, HostId(0), flow).unwrap();
    let built = network.build().unwrap();
    let mut run = Both::new(built.inputs);
    run.run(Time::ZERO + Duration::from_ms(5), &mut ()).unwrap();
    let sender = run.node(built.hosts[0]).host().unwrap().transport();
    let Some(Signal {
        value,
        switch: 0,
        port: 0,
    }) = sender.congestion(0).unwrap().0
    else {
        panic!("{:?}", sender.congestion(0).unwrap().0);
    };
    // whole packets of 1,500 bytes in an interval of 12,500: 8 or 9
    assert!(value <= 4, "{value}%");
}
