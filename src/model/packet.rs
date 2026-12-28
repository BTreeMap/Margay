//! what crosses a link: a packet's description, not its bytes

use super::cbfc::{CreditCounts, CreditUpdate};
use super::port::WhileDown;
use crate::kernel::Time;
use std::hash::{Hash, Hasher};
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
pub enum Trim {
    Never,
    Trimmable,
    Trimmed,
    /// by the port that faces the destination host: no other path would have fared better
    TrimmedLastHop,
}

impl Trim {
    pub fn trimmed(self) -> bool {
        matches!(self, Trim::Trimmed | Trim::TrimmedLastHop)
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
    /// place among the packets of a queue in `QueueDiscipline::Pfabric`, least first
    pub rank: u32,
    /// traffic class. class 0 is served first
    pub class: u8,
    pub ecn: Ecn,
    pub trim: Trim,
    pub header: H,
}

/// the headers of a packet on a link
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum Headers<H, G, M> {
    /// `shim`: of the switches' program, which writes there what one switch tells the next. a
    /// transport sees what `Program::signal` makes of it
    Transport { header: H, shim: G },
    /// of a message from the program at one end of the link to what is at the other
    Message(M),
}

impl<H, G, M> Headers<H, G, M> {
    /// the transport's header, and the shim. none for a message
    pub fn transport(&mut self) -> Option<(&mut H, &mut G)> {
        match self {
            Headers::Transport { header, shim } => Some((header, shim)),
            Headers::Message(_) => None,
        }
    }
}

impl<H, G, M> Packet<Headers<H, G, M>> {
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
            Headers::Transport { header, shim } => {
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
            Headers::Message(message) => Err(message),
        }
    }
}

impl<H> Packet<H> {
    /// in class 0, not ECN-capable, never trimmed, with an entropy value and a rank of 0.
    /// others change that: `Packet { class: 1, ..Packet::new(dst, src, bytes, header) }`
    #[inline(always)]
    pub const fn new(dst: Address, src: Address, bytes: u32, header: H) -> Packet<H> {
        Packet {
            dst,
            src,
            bytes,
            entropy: 0,
            rank: 0,
            class: 0,
            ecn: Ecn::NotEct,
            trim: Trim::Never,
            header,
        }
    }

    /// the same packet with another header
    pub(super) fn with<I>(&self, header: I) -> Packet<I> {
        Packet {
            dst: self.dst,
            src: self.src,
            bytes: self.bytes,
            entropy: self.entropy,
            rank: self.rank,
            class: self.class,
            ecn: self.ecn,
            trim: self.trim,
            header,
        }
    }

    /// the packet without its header, and that
    pub(super) fn take(self) -> (Packet<()>, H) {
        (self.with(()), self.header)
    }

    /// the packet as switches see it, before any has
    #[inline(always)]
    pub(super) fn seal<G, M>(self, shim: G) -> Packet<Headers<H, G, M>> {
        self.map(|header| Headers::Transport { header, shim })
    }

    /// the same packet with what `change` makes of its header
    #[inline(always)]
    pub(super) fn map<I>(self, change: impl FnOnce(H) -> I) -> Packet<I> {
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
            header: change(header),
        }
    }
}

/// what a link carries
#[derive(Clone, PartialEq, Eq, Debug)]
#[non_exhaustive]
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
    /// credit-based flow control, between the two ends of a link
    Credits(CreditUpdate, CreditCounts),
    /// from an optical circuit switch: light is gone from this link, and is back at `until`.
    /// what a port does with its packets meanwhile goes with it
    LossOfSignal {
        until: Time,
        packets: WhileDown,
    },
}

/// ports of an optical circuit switch, each with the one to connect it to, or nothing. all
/// at once
pub type Connections = Arc<[(u32, Option<u32>)]>;

/// bytes of a pause frame, of a CC_Update, and of a command without its connections
pub(super) const CONTROL: u32 = 64;

impl<P> Frame<P> {
    pub fn bytes(&self) -> u32 {
        match self {
            Frame::Packet(packet) => packet.bytes,
            Frame::Pause { .. } | Frame::Credits(..) => CONTROL,
            Frame::Connect(connections) => CONTROL + 8 * connections.len() as u32,
            Frame::LossOfSignal { .. } => 0,
        }
    }
}

// a packet of a transport hashes as its header does: a network without programs and
// without pauses has the checksum it had before there were any
impl<H: Hash, G: Hash, M: Hash> Hash for Headers<H, G, M> {
    fn hash<S: Hasher>(&self, state: &mut S) {
        match self {
            Headers::Transport { header, shim } => (header, shim).hash(state),
            Headers::Message(message) => (u64::MAX, message).hash(state),
        }
    }
}

impl<P: Hash> Hash for Frame<P> {
    fn hash<S: Hasher>(&self, state: &mut S) {
        match self {
            Frame::Packet(packet) => packet.hash(state),
            Frame::Pause { class, paused } => (u64::MAX, class, paused).hash(state),
            Frame::Connect(connections) => (u64::MAX - 1, connections).hash(state),
            Frame::LossOfSignal { until, packets } => (u64::MAX - 2, until, packets).hash(state),
            Frame::Credits(update, counts) => (u64::MAX - 3, update, counts).hash(state),
        }
    }
}
