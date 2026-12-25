//! forwards a frame toward the switch its destination hangs off.
//! simplified: the time a real switch takes inside is part of the links into
//! it, so a frame is queued the instant it arrives here

use super::frame::{Address, Frame};
use super::port::Port;
use super::{Record, Signal};
use crate::kernel::{Outbox, Time};
use crate::rapid;

/// a switch
#[derive(Clone)]
pub struct Switch<H> {
    number: u32,
    ports: Vec<Port<H>>,
    /// per switch a frame may be for: which of `paths` leads there
    route: Vec<u32>,
    /// sets of ports, each the first hops of the shortest paths to some switch
    paths: Vec<Vec<u32>>,
    salt: u64,
    among: Among,
}

/// how a switch chooses among the first hops of equal paths
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Among {
    /// by a hash of both addresses and the entropy, salted for each switch: the sender
    /// does not know the path
    Hash,
    /// by the entropy as a number: with `n` to choose from, hop `entropy % n`, and
    /// `entropy / n` goes on. the sender names the path
    Digit,
}

impl<H> Switch<H> {
    /// switch `number`. `paths[route[s]]`: the ports toward switch `s`
    pub fn new(
        number: u32,
        ports: Vec<Port<H>>,
        (route, paths): (Vec<u32>, Vec<Vec<u32>>),
        (among, salt): (Among, u64),
    ) -> Switch<H> {
        Switch {
            number,
            ports,
            route,
            paths,
            salt,
            among,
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
        let mut frame = match signal {
            Signal::Frame(frame) => frame,
            Signal::Free(port) => {
                self.ports[port as usize].free(now, out);
                return;
            }
            Signal::Down {
                port,
                until,
                frames,
            } => {
                if let Some(port) = self.ports.get_mut(port as usize) {
                    port.down(now, (until, frames), out);
                }
                return;
            }
            Signal::Wake(_) | Signal::Start(_) | Signal::Circuit { .. } => return,
        };
        match self
            .toward(&mut frame)
            .and_then(|port| self.ports.get_mut(port as usize))
        {
            Some(port) => {
                port.offer(now, frame, out);
            }
            None => out.record(|| Record::Unroutable { to: frame.to }),
        }
    }

    fn toward(&self, frame: &mut Frame<H>) -> Option<u32> {
        if frame.to.switch == self.number {
            return Some(frame.to.port);
        }
        let ports = self
            .paths
            .get(*self.route.get(frame.to.switch as usize)? as usize)?;
        let count = u32::try_from(ports.len()).ok().filter(|count| *count > 0)?;
        let pick = match self.among {
            Among::Hash => {
                let address = |host: Address| u64::from(host.switch) << 32 | u64::from(host.port);
                let flow = [address(frame.from), address(frame.to), frame.entropy.into()];
                let hash = rapid::hash(&flow, self.salt);
                ((u128::from(hash) * u128::from(count)) >> 64) as u32
            }
            Among::Digit => {
                let digit = frame.entropy % count;
                frame.entropy /= count;
                digit
            }
        };
        ports.get(pick as usize).copied()
    }
}
