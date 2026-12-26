//! what runs above the transport at a host: it starts flows and hears of their end

use super::directory::HostId;
use super::host::Flow;
use crate::kernel::{Duration, Time};
use std::convert::Infallible;
use std::hash::Hash;

pub trait Application: Sized {
    type Timer: Hash + Clone;
    type Input: Hash + Clone;
    type Record;

    fn input<S: Socket<Self>>(&mut self, input: Self::Input, socket: &mut S);
    fn timer<S: Socket<Self>>(&mut self, timer: Self::Timer, socket: &mut S);
    /// the transport is done with `flow`, which this application started. a transport
    /// with acknowledgements says so when the last byte is acknowledged
    fn sent<S: Socket<Self>>(&mut self, _flow: Flow, _socket: &mut S) {}
    /// flow `id` from `src` has arrived in full
    fn received<S: Socket<Self>>(&mut self, _src: HostId, _id: u32, _socket: &mut S) {}
}

/// what an application may do during one call
pub trait Socket<A: Application> {
    fn now(&self) -> Time;
    fn host(&self) -> HostId;
    /// hands `flow` to the transport
    fn start(&mut self, flow: Flow);
    fn timer(&mut self, delay: Duration, timer: A::Timer);
    fn record(&mut self, record: impl Fn() -> A::Record);
}

/// open-loop: starts each flow it is given as an input event, whatever became of the others
#[derive(Clone, Copy, Default, Debug)]
pub struct Arrivals;

impl Application for Arrivals {
    type Timer = Infallible;
    type Input = Flow;
    type Record = Infallible;

    fn input<S: Socket<Arrivals>>(&mut self, flow: Flow, socket: &mut S) {
        socket.start(flow);
    }

    fn timer<S: Socket<Arrivals>>(&mut self, timer: Infallible, _: &mut S) {
        match timer {}
    }
}

/// closed-loop: one member of a ring all-reduce. in each step every member sends a chunk
/// to the next and receives one from the one before. it begins the next step `compute`
/// after its chunk is sent and the chunk for it has arrived. `Start` begins step 0
#[derive(Clone, Debug)]
pub struct Ring {
    next: HostId,
    /// payload bytes sent per step
    chunk: u64,
    /// 2 (n - 1) for an all-reduce over n members
    steps: u32,
    compute: Duration,
    /// the step in progress
    step: u32,
    sent: u32,
    arrived: u32,
    began: Option<Time>,
    computing: bool,
}

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct Start;

/// written by a member when its last step ends
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct RingDone {
    pub steps: u32,
    /// from `Start` to the end of the last step
    pub took: Duration,
}

impl Ring {
    pub fn new(next: HostId, chunk: u64, steps: u32, compute: Duration) -> Ring {
        Ring {
            next,
            chunk,
            steps,
            compute,
            step: 0,
            sent: 0,
            arrived: 0,
            began: None,
            computing: false,
        }
    }

    /// steps ended so far
    pub fn step(&self) -> u32 {
        self.step
    }

    fn send<S: Socket<Ring>>(&mut self, socket: &mut S) {
        socket.start(Flow {
            dst: self.next,
            id: self.step,
            size: self.chunk,
        });
    }

    /// ends the step in progress if its chunk is sent and the chunk for it is here
    fn advance<S: Socket<Ring>>(&mut self, socket: &mut S) {
        let Some(began) = self.began.filter(|_| !self.computing) else {
            return;
        };
        if self.step >= self.steps || self.sent <= self.step || self.arrived <= self.step {
            return;
        }
        self.step += 1;
        if self.step == self.steps {
            let (steps, took) = (self.steps, socket.now() - began);
            return socket.record(|| RingDone { steps, took });
        }
        match self.compute == Duration::ZERO {
            true => self.send(socket),
            false => {
                self.computing = true;
                socket.timer(self.compute, ());
            }
        }
    }
}

impl Application for Ring {
    type Timer = ();
    type Input = Start;
    type Record = RingDone;

    fn input<S: Socket<Ring>>(&mut self, _: Start, socket: &mut S) {
        if self.began.is_none() && self.steps > 0 {
            self.began = Some(socket.now());
            self.send(socket);
        }
    }

    fn timer<S: Socket<Ring>>(&mut self, _: (), socket: &mut S) {
        self.computing = false;
        self.send(socket);
    }

    fn sent<S: Socket<Ring>>(&mut self, _: Flow, socket: &mut S) {
        self.sent += 1;
        self.advance(socket);
    }

    fn received<S: Socket<Ring>>(&mut self, _: HostId, _: u32, socket: &mut S) {
        self.arrived += 1;
        self.advance(socket);
    }
}
