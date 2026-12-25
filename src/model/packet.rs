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
    /// a full queue may trim it to its header
    pub trimmable: bool,
    pub trimmed: bool,
    pub header: H,
}
