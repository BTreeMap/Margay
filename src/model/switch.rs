//! forwards a frame toward the switch its destination hangs off.
//! simplified: the time a real switch takes inside is part of the links into
//! it, so a frame is queued the instant it arrives here

use super::frame::Frame;
use super::port::Port;
use super::random::mix;
use super::{Record, Signal};
use crate::kernel::{Outbox, Time};

/// a switch
pub struct Switch<H> {
    number: u32,
    ports: Vec<Port<H>>,
    /// per switch a frame may be for: which of `paths` leads there
    route: Vec<u32>,
    /// sets of ports, each the first hops of the shortest paths to some switch
    paths: Vec<Vec<u32>>,
    salt: u64,
}

impl<H> Switch<H> {
    /// switch `number`. `paths[route[s]]`: the ports toward switch `s`
    pub fn new(
        number: u32,
        ports: Vec<Port<H>>,
        route: Vec<u32>,
        paths: Vec<Vec<u32>>,
        salt: u64,
    ) -> Switch<H> {
        Switch {
            number,
            ports,
            route,
            paths,
            salt,
        }
    }

    /// ports, by number
    pub fn ports(&self) -> &[Port<H>] {
        &self.ports
    }

    pub(super) fn handle<W, S, R>(
        &mut self,
        now: Time,
        signal: Signal<H, W, S>,
        out: &mut Outbox<Signal<H, W, S>, Record<R>>,
    ) {
        let frame = match signal {
            Signal::Frame(frame) => frame,
            Signal::Free(port) => return self.ports[port as usize].free(now, out),
            Signal::Wake(_) | Signal::Start(_) => return,
        };
        match self
            .toward(&frame)
            .and_then(|port| self.ports.get_mut(port as usize))
        {
            Some(port) => {
                port.offer(now, frame, out);
            }
            None => out.record(|| Record::Unroutable { to: frame.to }),
        }
    }

    /// equal paths: one by a hash of what stays the same along the path
    fn toward(&self, frame: &Frame<H>) -> Option<u32> {
        if frame.to.switch == self.number {
            return Some(frame.to.port);
        }
        let ports = self
            .paths
            .get(*self.route.get(frame.to.switch as usize)? as usize)?;
        let flow = u64::from(frame.from.switch) << 32 | u64::from(frame.from.port);
        let hash =
            mix(mix(flow ^ self.salt) ^ u64::from(frame.to.port) << 32 ^ u64::from(frame.entropy));
        ports
            .get(((u128::from(hash) * ports.len() as u128) >> 64) as usize)
            .copied()
    }
}
