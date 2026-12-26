#![doc = include_str!("ns3-datacenter-4dd55d8.md")]

use super::Source;
use crate::kernel::Duration;
use crate::model::buffer::{Alpha, Buffer, Pfc, Xoff};
use crate::model::port::{MarkAt, Marking};
use crate::model::roce::control::Rate;
use crate::model::roce::{Config, dcqcn, dctcp, hpcc, powertcp, timely};

/// the simulator
pub const SOURCE: Source = Source {
    name: "ns3-datacenter-4dd55d8",
    title: "ns3-datacenter at commit 4dd55d8, src/point-to-point/model/rdma-hw.cc and examples/PowerTCP",
    link: "https://github.com/inet-tub/ns3-datacenter/tree/4dd55d8",
    notes: include_str!("ns3-datacenter-4dd55d8.md"),
};

/// payload of a full packet
pub const MSS: u32 = 1_000;
/// PPP, IPv4, UDP and the sequence number
pub const HEADER: u32 = 48;
/// telemetry of a path in a data packet and its ACK, for HPCC and PowerTCP
pub const TELEMETRY: u32 = 42;
/// a timestamp in a data packet, for TIMELY
pub const TIMESTAMP: u32 = 8;
/// an ACK without telemetry, and with it
pub const ACK: u32 = 60;
pub const TELEMETRY_ACK: u32 = 88;

/// longest round trip of the 256 hosts of `topology-256.txt`, for a packet of `MSS` one way
pub const BASE_RTT: Duration = Duration::from_ns(28_960);
pub const LEAST: Rate = Rate::mbps(100);

/// data and ACKs in one class, an ACK for every packet. `repace` for HPCC and PowerTCP
pub const fn roce(header: u32, ack: u32, repace: bool) -> Config {
    Config {
        mss: MSS,
        header,
        ack,
        class: 1,
        ack_class: 1,
        ack_every: 1,
        nack_interval: Duration::from_us(500),
        rto: None,
        repace,
    }
}

/// `hpcc`
pub const fn hpcc(line: Rate) -> hpcc::Config {
    hpcc::Config {
        line,
        least: LEAST,
        base_rtt: BASE_RTT,
        utilization: 0.95,
        stages: 5,
        additive: Rate::mbps(50),
    }
}

/// `powerInt`
pub const fn powertcp(line: Rate) -> powertcp::Config {
    powertcp::Config {
        line,
        least: LEAST,
        base_rtt: BASE_RTT,
        signal: powertcp::Signal::Telemetry,
        gain: 0.9,
        additive: Rate::mbps(150),
        utilization: 0.95,
        least_current: 0.5,
    }
}

/// `powerDelay`
pub const fn theta_powertcp(line: Rate) -> powertcp::Config {
    powertcp::Config {
        signal: powertcp::Signal::Rtt,
        gain: 0.7,
        utilization: 1.05,
        ..powertcp(line)
    }
}

/// `timely`
pub const fn timely(line: Rate) -> timely::Config {
    timely::Config {
        line,
        least: LEAST,
        gain: 0.875,
        decrease: 0.8,
        low: Duration::from_us(50),
        high: Duration::from_us(500),
        min_rtt: Duration::from_us(20),
        additive: Rate::mbps(50),
        hyper: Rate::mbps(100),
        hyperactive: 5,
        window: Some(BASE_RTT),
    }
}

/// `dcqcn`
pub const fn dcqcn(line: Rate) -> dcqcn::Config {
    dcqcn::Config {
        line,
        least: LEAST,
        gain: 0.003_906_25,
        alpha_interval: Duration::from_us(1),
        cut: dcqcn::Cut::Every(Duration::from_us(4)),
        clamp: false,
        increase_timer: Duration::from_us(900),
        increase_bytes: None,
        fast_recovery: 1,
        additive: Rate::mbps(50),
        hyper: Rate::mbps(100),
        window: Some(BASE_RTT),
    }
}

/// `dctcp`
pub const fn dctcp(line: Rate) -> dctcp::Config {
    dctcp::Config {
        line,
        least: LEAST,
        mss: MSS,
        gain: 0.003_906_25,
        additive: Rate::mbps(1_000),
        window: Some(BASE_RTT),
    }
}

/// at a port of 25, 50, 100 Gb/s and so on
pub const fn marking(gbps: u64) -> Marking {
    Marking {
        kmin: 4_000 * gbps,
        kmax: 16_000 * gbps,
        pmax: 200_000,
        at: MarkAt::Dequeue,
        last_hop: true,
    }
}

/// 4 MiB and `headroom` bytes for what comes after a pause
pub const fn buffer(headroom: u64) -> Buffer {
    Buffer {
        size: (4 << 20) + headroom,
        alpha: None,
        pfc: Some(Pfc {
            classes: 1 << 1,
            xoff: Xoff::Free(Alpha(1, 8)),
            resume: 0,
        }),
    }
}
