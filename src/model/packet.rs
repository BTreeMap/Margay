//! what crosses a link: a packet's description, not its bytes

use super::port::WhileDown;
use crate::kernel::Time;
use std::sync::Arc;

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
    /// place among the packets of a queue in `Order::Rank`, least first
    pub rank: u32,
    /// traffic class. class 0 is served first
    pub class: u8,
    pub ecn: Ecn,
    pub trim: Trimming,
    pub header: H,
}

/// a packet of a transport as switches see it: `shim` is for the programs of switches,
/// which put into it what one tells the next. a transport sees of it what `Program::signal`
/// makes of it
#[derive(Clone, PartialEq, Eq, Hash, Debug)]
pub struct Carried<H, G> {
    pub header: H,
    pub shim: G,
}

/// what a packet on a link is
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum Payload<C, M> {
    Transport(C),
    /// from the program at one end of the link to what is at the other
    Message(M),
}

impl<H, G, M> Payload<Carried<H, G>, M> {
    /// none for a message
    pub fn carried(&mut self) -> Option<&mut Carried<H, G>> {
        match self {
            Payload::Transport(carried) => Some(carried),
            Payload::Message(_) => None,
        }
    }
}

impl<H, G, M> Packet<Payload<Carried<H, G>, M>> {
    /// what the transport at a host sent and the shim it came with, or a message
    #[inline(always)]
    pub(super) fn open(self) -> Result<(Packet<H>, G), M> {
        let Packet {
            dst,
            src,
            bytes,
            entropy,
            rank,
            class,
            ecn,
            trim,
            header,
        } = self;
        match header {
            Payload::Transport(Carried { header, shim }) => {
                let packet = Packet {
                    dst,
                    src,
                    bytes,
                    entropy,
                    rank,
                    class,
                    ecn,
                    trim,
                    header,
                };
                Ok((packet, shim))
            }
            Payload::Message(message) => Err(message),
        }
    }
}

impl<H> Packet<H> {
    /// the packet as switches see it, before any has
    #[inline(always)]
    pub(super) fn seal<G, M>(self, shim: G) -> Packet<Payload<Carried<H, G>, M>> {
        let Packet {
            dst,
            src,
            bytes,
            entropy,
            rank,
            class,
            ecn,
            trim,
            header,
        } = self;
        Packet {
            dst,
            src,
            bytes,
            entropy,
            rank,
            class,
            ecn,
            trim,
            header: Payload::Transport(Carried { header, shim }),
        }
    }
}

/// what a link carries
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum Frame<P> {
    Packet(Packet<P>),
    /// priority flow control, IEEE 802.1Qbb: the far end stops sending `class`, or goes on.
    /// simplified: a pause lasts until it is lifted, where the standard gives it a time
    Pause {
        class: u8,
        paused: bool,
    },
    /// a command to an optical circuit switch, at any port of it
    Connect(Connections),
    /// from an optical circuit switch: light is gone from this link, and is back at `until`.
    /// what a port does with its packets meanwhile goes with it
    Dark {
        until: Time,
        packets: WhileDown,
    },
}

/// ports of an optical circuit switch, each with the one to connect it to, or nothing. all
/// at once
pub type Connections = Arc<[(u32, Option<u32>)]>;

/// bytes of a pause frame, and of a command without its connections
pub(super) const CONTROL: u32 = 64;

impl<P> Frame<P> {
    pub fn bytes(&self) -> u32 {
        match self {
            Frame::Packet(packet) => packet.bytes,
            Frame::Pause { .. } => CONTROL,
            Frame::Connect(connections) => CONTROL + 8 * connections.len() as u32,
            Frame::Dark { .. } => 0,
        }
    }
}

// a packet of a transport hashes as its header does: a network without programs and
// without pauses has the checksum it had before there were any
impl<C: std::hash::Hash, M: std::hash::Hash> std::hash::Hash for Payload<C, M> {
    fn hash<S: std::hash::Hasher>(&self, state: &mut S) {
        match self {
            Payload::Transport(carried) => carried.hash(state),
            Payload::Message(message) => (u64::MAX, message).hash(state),
        }
    }
}

impl<P: std::hash::Hash> std::hash::Hash for Frame<P> {
    fn hash<S: std::hash::Hasher>(&self, state: &mut S) {
        match self {
            Frame::Packet(packet) => packet.hash(state),
            Frame::Pause { class, paused } => (u64::MAX, class, paused).hash(state),
            Frame::Connect(connections) => (u64::MAX - 1, connections).hash(state),
            Frame::Dark { until, packets } => (u64::MAX - 2, until, packets).hash(state),
        }
    }
}
