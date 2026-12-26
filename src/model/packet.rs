//! what crosses a link: a packet's description, not its bytes

/// a host, by the switch port it attaches to
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Debug)]
pub struct Address {
    pub switch: u32,
    pub port: u32,
}

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Ecn {
    NotEct,
    Ect,
    Ce,
}

/// whether a full queue may cut the packet to its header, and whether one has: the
/// DSCP_TRIMMABLE, DSCP_TRIMMED and DSCP_TRIMMED_LASTHOP of UE 1.1, 3.6.4.4.
/// two bytes, so that it fills a word with `class` and `ecn` and the three move as one:
/// as one byte it costs 6 instructions more per packet-hop
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
#[repr(u16)]
pub enum Trimming {
    Never,
    Trimmable,
    Trimmed,
    /// by the port that faces the destination host: no other path would have fared better
    TrimmedLastHop,
}

impl Trimming {
    pub fn trimmed(self) -> bool {
        matches!(self, Trimming::Trimmed | Trimming::TrimmedLastHop)
    }
}

#[derive(Clone, PartialEq, Eq, Hash, Debug)]
pub struct Packet<H> {
    pub dst: Address,
    pub src: Address,
    /// Ethernet frame size: destination address to FCS
    pub bytes: u32,
    /// entropy value: what switches hash for ECMP
    pub entropy: u32,
    /// traffic class. class 0 is served first
    pub class: u8,
    pub ecn: Ecn,
    pub trim: Trimming,
    pub header: H,
}
