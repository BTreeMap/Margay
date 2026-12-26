//! Congestion Signaling (CSIG) of UE 1.1, section 4.2: a packet carries the worst value of one
//! measure among the ports on its way, and which port it was. the receiver's answer takes
//! both back to the sender. simplified: every packet has a tag, a tag takes no bytes on the
//! wire, and values are not quantized. not written: the measure of delay, and that of queue
//! depth, which the standard leaves optional

use super::{Hop, Program, Signal};
use crate::kernel::Duration;
use crate::model::packet::Carried;
use std::convert::Infallible;

/// every switch of a network is to have the same
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Csig {
    pub measure: Measure,
    /// over which a port takes its rate: `presets::ue_1_1::CSIG_INTERVAL`
    pub interval: Duration,
}

/// what a port says of itself. the least is the worst
#[derive(Clone, Copy, PartialEq, Eq, Default, Debug)]
pub enum Measure {
    /// min(ABW): bytes a second that the link could have carried on top
    #[default]
    Available,
    /// min(ABW/C): the same in percent of the link
    AvailableShare,
}

#[derive(Clone, Copy, PartialEq, Eq, Hash, Default, Debug)]
pub struct Tag {
    worst: Option<Signal>,
    /// in an answer: switches leave it as it is
    back: bool,
}

/// the traffic of a port, by intervals counted from the start of the run
#[derive(Clone, Copy, Default, Debug)]
pub struct Meter {
    measure: Measure,
    interval: Duration,
    at: (u32, u32),
    /// the interval of the last packet, and what the port had sent before its first one
    number: u64,
    sent: u64,
    /// bytes in the interval before it
    last: u64,
}

impl Meter {
    /// what the port could have carried on top in the last whole interval
    fn value(&mut self, hop: &Hop) -> u64 {
        let interval = self.interval.as_ps();
        let number = hop.now.as_ps() / interval;
        if number != self.number {
            let next = number == self.number + 1;
            self.last = if next { hop.sent - self.sent } else { 0 };
            (self.number, self.sent) = (number, hop.sent);
        }
        let capacity = interval / hop.speed.byte().as_ps();
        let left = capacity.saturating_sub(self.last);
        match self.measure {
            Measure::Available => {
                (u128::from(left) * 1_000_000_000_000 / u128::from(interval)) as u64
            }
            Measure::AvailableShare => left * 100 / capacity.max(1),
        }
    }
}

impl<H> Program<H> for Csig {
    type Shim = Tag;
    type Message = Infallible;
    type Timer = Infallible;
    type Input = Infallible;
    type Record = Infallible;
    type Egress = Meter;

    const PORT_BY_PORT: bool = true;

    fn egress(&self, switch: u32, port: u32) -> Meter {
        assert!(self.interval > Duration::ZERO, "a rate needs an interval");
        Meter {
            measure: self.measure,
            interval: self.interval,
            at: (switch, port),
            ..Meter::default()
        }
    }

    #[inline(always)]
    fn departs(meter: &mut Meter, hop: &Hop, packet: &mut Carried<H, Tag>) {
        // an answer and a trimmed packet count as traffic, and their tags stay
        let value = meter.value(hop);
        let Tag { worst, back } = &mut packet.shim;
        let open = !*back && !hop.trimmed;
        if open && worst.is_none_or(|worst| value < worst.value) {
            let (switch, port) = meter.at;
            *worst = Some(Signal {
                value,
                switch,
                port,
            });
        }
    }

    #[inline(always)]
    fn signal(tag: &Tag) -> Option<Signal> {
        tag.worst
    }

    #[inline(always)]
    fn reflect(tag: &Tag) -> Tag {
        match tag.back {
            true => Tag::default(),
            false => Tag { back: true, ..*tag },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::kernel::Time;
    use crate::model::port::Speed;

    /// a port of 8 Gb/s, 1,000 bytes a microsecond, over intervals of 1 us. it sends 300 bytes
    /// in the first, 600 in the second, none in the third
    #[test]
    fn a_port_says_what_its_last_whole_interval_left() {
        let csig = Csig {
            measure: Measure::AvailableShare,
            interval: Duration::from_us(1),
        };
        let mut meter = Program::<()>::egress(&csig, 3, 4);
        let mut said = |ns, sent, trimmed, shim| {
            let hop = Hop {
                now: Time::ZERO + Duration::from_ns(ns),
                port: 4,
                speed: Speed::gbps(8),
                bytes: 300,
                trimmed,
                queue: 0,
                sent,
            };
            let mut packet = Carried { header: (), shim };
            Csig::departs(&mut meter, &hop, &mut packet);
            packet.shim
        };
        let tag = |value| {
            let (switch, port) = (3, 4);
            Tag {
                worst: Some(Signal {
                    value,
                    switch,
                    port,
                }),
                back: false,
            }
        };
        assert_eq!(said(500, 0, false, Tag::default()), tag(100));
        assert_eq!(said(1_000, 300, false, Tag::default()), tag(70));
        // the worst of a way stays, and so does what a trimmed packet or an answer has
        assert_eq!(said(1_300, 600, false, tag(60)), tag(60));
        assert_eq!(said(2_100, 900, true, tag(60)), tag(60));
        let answer = <Csig as Program<()>>::reflect(&tag(60));
        assert_eq!(said(2_200, 900, false, answer), answer);
        assert_eq!(<Csig as Program<()>>::signal(&answer), tag(60).worst);
        assert_eq!(said(2_300, 900, false, tag(60)), tag(40));
        // an interval without a packet, and then the next
        assert_eq!(said(4_100, 900, false, Tag::default()), tag(100));
    }
}
