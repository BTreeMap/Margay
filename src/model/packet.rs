//! what crosses a link: a packet's description, not its bytes

/// a host: the switch it hangs off, and the port there
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Debug)]
pub struct Address {
    /// number of the switch
    pub switch: u32,
    /// number of the port at that switch
    pub port: u32,
}

/// congestion mark of a packet
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Ecn {
    /// switches must not mark
    No,
    /// switches may mark
    Capable,
    /// a switch has marked
    Congested,
}

/// an Ethernet packet with the header of a transport
#[derive(Clone, PartialEq, Eq, Hash, Debug)]
pub struct Packet<H> {
    /// destination
    pub to: Address,
    /// origin
    pub from: Address,
    /// length from destination address to packet check sequence
    pub bytes: u32,
    /// what switches hash to choose among equal paths
    pub entropy: u32,
    /// queue it waits in at a port. class 0 leaves first
    pub class: u8,
    /// congestion mark
    pub ecn: Ecn,
    /// a full port may cut it to its headers
    pub trimmable: bool,
    /// a port has
    pub trimmed: bool,
    /// the transport's part
    pub header: H,
}
