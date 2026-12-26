#![doc = include_str!("mrc-2026.md")]

use super::{Source, ue_1_1};
use crate::kernel::Duration;
use crate::model::port::{Marking, Speed};
use crate::model::uet::{Config, EarlyLoss, Spraying};

/// the paper
pub const SOURCE: Source = Source {
    name: "mrc-2026",
    title: "Araujo et al., Resilient AI Supercomputer Networking using MRC and SRv6, 2026",
    link: "https://arxiv.org/abs/2605.04333",
    notes: include_str!("mrc-2026.md"),
};

/// payload of a full packet
pub const MSS: u32 = 4_096;
/// Ethernet, IPv6 in IPv6, UDP and RoCE headers, ICRC and FCS
pub const HEADER: u32 = 138;
/// EVs a connection uses, over all planes
pub const EVS: u16 = 128;

/// from the last bit into a switch to its egress queue
pub const SWITCH: Duration = Duration::from_ns(600);
/// a link between a NIC and its T0 switch, with what the NIC takes at that end
pub const NIC_LINK: Duration = Duration::from_ns(2_232);
/// a link between a T0 and a T1 switch
pub const FABRIC_LINK: Duration = Duration::from_ns(112);

/// MRC on a NIC with `planes` ports of `port`, where a full packet and its ACK take
/// `base_rtt` on the longest path. switches trim
pub const fn mrc(planes: u16, port: Speed, base_rtt: Duration) -> Config {
    let nic = Speed::per_byte(Duration::from_ps(port.byte().as_ps() / planes as u64));
    Config {
        mss: MSS,
        header: HEADER,
        class: 2,
        rtx_class: 1,
        nscc: Some(ue_1_1::nscc(nic, base_rtt, MSS + HEADER, true)),
        rccc: None,
        spraying: Spraying::Retire { probes: 3 },
        evs: EVS / planes,
        ack_gen_trigger: ue_1_1::ACK_GEN_TRIGGER,
        ack_gen_min_pkt_add: ue_1_1::ACK_GEN_MIN_PKT_ADD,
        rto: base_rtt.times(10),
        rto_doublings: ue_1_1::MAX_RTO_RETX_CNT,
        early_loss: Some(EarlyLoss {
            reordering_window: Duration::from_ps(base_rtt.as_ps() / 2),
            tail_loss_time: base_rtt.times(10),
        }),
        probe_interval: base_rtt.times(40),
    }
}

/// ECN marking for the classes of data: Ultra Ethernet's, but not at the port that faces
/// the receiver
pub const fn marking(plane_bdp: u64) -> Marking {
    Marking {
        last_hop: false,
        ..ue_1_1::marking(plane_bdp)
    }
}
