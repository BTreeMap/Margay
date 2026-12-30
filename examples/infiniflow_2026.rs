//! the victim of an incast under flow control alone (Tian et al., SIGCOMM 2026, Figure 2):
//!   cargo run --release --features mimalloc --example infiniflow_2026 [-- cbfc|pfc lanes]
//! four hosts send 5 MB each to one host from 1 ms on. one of them shares the link between the
//! two switches with a flow of 45 MB to an idle host, which began at time zero: the victim.
//! `lanes`: 1, or 2 for a virtual lane of its own for the victim. prints the FCT of each flow

use margay::kernel::{Duration, Parallel, Time};

use margay::model::roce::control::{Feedback, RateControl};
use margay::model::roce::{Config, Record as RoceRecord};
use margay::model::{
    Buffer, Cbfc, CreditLimit, Flow, HostId, Link, Network, Queue, Rate, Record, Roce, RoundRobin,
    Speed,
};
use std::error::Error;

const SPEED: Speed = Speed::gbps(100);

/// at line rate with a window
#[derive(Clone, Copy, Debug)]
struct Window(u64);

impl RateControl for Window {
    type Telemetry = ();

    fn on_ack(&mut self, _: &Feedback<()>) {}

    fn rate(&mut self, _: Time) -> Rate {
        Rate::of(SPEED)
    }

    fn window(&self) -> Option<u64> {
        Some(self.0)
    }
}

fn main() -> Result<(), Box<dyn Error>> {
    let words: Vec<String> = std::env::args().skip(1).collect();
    let lanes: u8 = words.get(1).map_or(Ok(1), |lanes| lanes.parse())?;
    let var = |name: &str, or: u64| std::env::var(name).map_or(or, |value| value.parse().unwrap());
    let link = Link::new(SPEED, Duration::from_us(1));
    // ACKs go first, and data takes turns packet by packet
    let queues: [Queue; 8] = std::array::from_fn(|class| Queue {
        round_robin: (class > 1).then_some(RoundRobin::Packet),
        ..Queue::new(1 << 40)
    });
    let mut network = Network::new(1);
    let each = 40_000_000 / 64 / 8;
    network.buffer(Buffer {
        cbfc: Some(Cbfc {
            classes: 0b1111_1110,
            credit_size: var("CREDIT", 1) as u32,
            overhead: 0,
            limit: CreditLimit::PerClass((each / var("CREDIT", 1)) as u32),
            cf_min_timer: var("MIN", 0) as u32,
            cc_msg_timer: Duration::from_us(10),
        }),
        ..Buffer::new(40_000_000)
    });
    let switches = [(); 2].map(|()| network.switch(Duration::ZERO));
    network.link(switches[0], switches[1], link, &queues)?;
    // hosts 0 and 1 at the first switch, 2, 3, 6, 7 and 8 at the second
    for host in 0..7u8 {
        let class = match host {
            0 => 3,
            1 if lanes == 2 => 2,
            1 => 3,
            _ => host,
        };
        let config = Config {
            class,
            ack_class: 1,
            ..margay::model::presets::hpcc_2019::roce(48, var("ACK", 60) as u32, false, false)
        };
        let roce = Roce::new(config, Window(var("WIN", 78_000)));
        network.host(
            switches[usize::from(host > 1)],
            link,
            (&queues, &queues),
            roce,
            (),
        )?;
    }
    let (start, size) = (Time::ZERO + Duration::from_ms(1), 5_000_000);
    network.start(
        Time::ZERO,
        HostId(1),
        Flow {
            dst: HostId(2),
            id: 0,
            size: 45_000_000,
        },
    )?;
    for from in [0, 4, 5, 6] {
        network.start(
            start,
            HostId(from),
            Flow {
                dst: HostId(3),
                id: 0,
                size,
            },
        )?;
    }
    let (inputs, _) = network.build()?;
    let mut trace = Vec::new();
    Parallel::new(inputs, 1).run(Time::MAX, &mut trace)?;
    for (_, node, record) in trace {
        match record {
            Record::Transport(RoceRecord::Done { size, fct, .. }) => {
                println!(
                    "host {} {size} bytes: FCT {:.3} us",
                    node.0,
                    fct.as_ps() as f64 / 1e6
                );
            }
            Record::Loss(loss) => println!("lost {loss:?}"),
            _ => {}
        }
    }
    Ok(())
}
