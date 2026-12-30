//! TCP over a packet network and, for 180 us in every 4.8 ms, over a circuit eight times as
//! fast (Mukerjee et al., Adapting TCP for Reconfigurable Datacenter Networks, NSDI 2020):
//!   cargo run --release --features mimalloc --example retcp_2020 [-- congestion small large ahead weeks]
//! 16 hosts of a rack send to 16 of another. the switch of a rack holds `small` packets for
//! the other rack, and `large` from `ahead` us before the circuit until it goes. `congestion`
//! is cubic, reno, dctcp, vegas, bbr or retcp. prints the share of the circuit in use, the
//! goodput of all flows, the median and the 99th percentile of the time packets take from
//! switch to switch, and the median, the 90th percentile and the most of the segments sent
//! again during a circuit.
//! both ideas of the paper are in `etalon`, written against the interfaces of the library: a
//! switch that makes room ahead of a circuit, and a window that follows it

mod etalon;
mod options;

use etalon::{Retcp, Testbed, Tor};
use margay::kernel::Duration;
use margay::model::presets::retcp_2020::{
    CIRCUIT_DELAY, CIRCUIT_SPEED, DAY, HOST_SPEED, HOSTS_PER_RACK, MARKING_THRESHOLDS, NIGHT,
    PACKET_DELAY, PACKET_SPEED, RACKS, RESIZED_VOQ_PACKETS, TCP, VOQ_PACKETS,
};
use margay::model::presets::{bbr_2016, linux_6_18, ns_3_49};
use margay::model::tcp::{Algorithm, Config, EcnMode};
use options::numbers;
use std::error::Error;

const TESTBED: Testbed = Testbed {
    slots: RACKS - 1,
    night: NIGHT,
    day: DAY,
    hosts_per_rack: HOSTS_PER_RACK,
    host: HOST_SPEED,
    packet: (PACKET_SPEED, PACKET_DELAY),
    circuit: (CIRCUIT_SPEED, CIRCUIT_DELAY),
};

fn main() -> Result<(), Box<dyn Error>> {
    let words: Vec<String> = std::env::args().skip(1).collect();
    let congestion = words.first().map_or("retcp", String::as_str);
    let defaults = [VOQ_PACKETS as u64, RESIZED_VOQ_PACKETS as u64, 150, 3_000];
    let [small, large, ahead, weeks] = numbers(words.get(1..).unwrap_or_default(), defaults)?;
    let (small, large) = (small as usize, large as usize);
    let ahead = Duration::from_us(ahead);
    let mut tor = Tor {
        room: [(small, usize::MAX), (large, usize::MAX)],
        ahead,
        echo: false,
        tells: false,
    };
    let with = |algorithm: Algorithm, tor| etalon::run(TESTBED, (TCP, algorithm), tor, weeks);
    let outcome = match congestion {
        "cubic" => with(linux_6_18::CUBIC, tor),
        "reno" => with(linux_6_18::RENO, tor),
        "bbr" => with(bbr_2016::bbr(1), tor),
        "vegas" => with(ns_3_49::VEGAS, tor),
        "dctcp" => {
            let ecn = EcnMode::Dctcp(linux_6_18::DCTCP);
            tor.room = [
                (small, MARKING_THRESHOLDS[0]),
                (large, MARKING_THRESHOLDS[1]),
            ];
            let tcp = Config { ecn, ..TCP };
            etalon::run(TESTBED, (tcp, linux_6_18::RENO), tor, weeks)
        }
        "retcp" => {
            tor.echo = true;
            etalon::run(TESTBED, (TCP, Retcp::default()), tor, weeks)
        }
        other => Err(format!("no congestion control '{other}'").into()),
    }?;
    println!("{outcome}");
    Ok(())
}
