//! congestion control: how cwnd grows on an ACK and where ssthresh goes on congestion.
//! the sender finds losses and recovers from them the same way for every algorithm

use super::Cause;
use super::cubic::Cubic;
use super::reno::{Increase, Reno};
use crate::kernel::{Duration, Time};

/// of one flow, in bytes
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Window {
    pub cwnd: u64,
    pub ssthresh: u64,
}

/// an ACK of new data, with no loss recovery and no reduction under way
#[derive(Clone, Copy, Debug)]
pub struct Ack {
    pub now: Time,
    pub mss: u64,
    /// bytes it newly acknowledges. how many of them count is for the algorithm to say
    pub acked: u64,
    /// smoothed RTT (RFC 6298)
    pub srtt: Duration,
}

/// one per flow, cloned from the one its `Tcp` was made with
pub trait CongestionControl: Clone {
    /// slow start and congestion avoidance
    fn on_ack(&mut self, window: &mut Window, ack: &Ack);

    /// congestion found by `cause`, with `flight` bytes sent and not acknowledged.
    /// returns ssthresh. for `Cause::Ecn` DCTCP sets the window instead, and the call
    /// only says that cwnd is reduced
    fn reduce(&mut self, cause: Cause, window: &Window, flight: u64, mss: u64) -> u64;
}

/// the algorithms written here, so that hosts of one network may differ in theirs
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Algorithm {
    Reno(Reno),
    Cubic(Cubic),
}

impl Algorithm {
    /// RFC 5681 to the letter
    pub const RENO: Algorithm = Algorithm::Reno(Reno::new(Increase::PerAck, 1));
}

impl CongestionControl for Algorithm {
    #[inline(always)]
    fn on_ack(&mut self, window: &mut Window, ack: &Ack) {
        match self {
            Algorithm::Reno(reno) => reno.on_ack(window, ack),
            Algorithm::Cubic(cubic) => cubic.on_ack(window, ack),
        }
    }

    fn reduce(&mut self, cause: Cause, window: &Window, flight: u64, mss: u64) -> u64 {
        match self {
            Algorithm::Reno(reno) => reno.reduce(cause, window, flight, mss),
            Algorithm::Cubic(cubic) => cubic.reduce(cause, window, flight, mss),
        }
    }
}
