#![doc = include_str!("conweave-ns3-236a801.md")]

use super::{Source, hpcc_2019, irn_2018};
use crate::kernel::Duration;
use crate::model::buffer::{Alpha, Buffer, Pfc, Xoff};
use crate::model::port::{Link, Speed};
use crate::model::roce::{Config, Irn};

/// the simulator
pub const SOURCE: Source = Source {
    name: "conweave-ns3-236a801",
    title: "conweave-ns3 at commit 236a801, the simulator of ConWeave (SIGCOMM 2023)",
    link: "https://github.com/conweave-project/conweave-ns3/tree/236a801",
    notes: include_str!("conweave-ns3-236a801.md"),
};

/// leaves, spines, and hosts at a leaf: the shape `LeafSpine::new` takes
pub const SHAPE: (u32, u32, u32) = (8, 8, 16);
pub const LINK: Link = Link::new(Speed::gbps(100), Duration::from_us(1));

pub const ROCE: Config = hpcc_2019::roce(48, 60, false, true);

pub const IRN: Config = Config {
    irn: Some(Irn {
        cap: 104,
        few: 4,
        rto_low: Duration::from_us(100),
    }),
    ..irn_2018::IRN
};

/// what the queues of a leaf share of `size` bytes, without PFC
pub const fn lossy(size: u64) -> Buffer {
    Buffer {
        alpha: Some(Alpha(1, 1)),
        ..Buffer::new(size - 24 * 8 * 1_048)
    }
}

/// and with it
pub const fn lossless(size: u64) -> Buffer {
    Buffer {
        pfc: Some(Pfc {
            classes: 1 << 1,
            xoff: Xoff::Free(Alpha(1, 16)),
            resume: 0,
        }),
        ..Buffer::new(size - 24 * (8 * 1_048 + 27_096))
    }
}
