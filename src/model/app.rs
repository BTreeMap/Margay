//! what runs above the transport at a host: it starts flows and hears of their end

use super::directory::HostId;
use super::host::Flow;
use crate::kernel::{Duration, Time};
use std::convert::Infallible;
use std::hash::Hash;

pub trait Application: Sized {
    type Timer: Hash + Clone;
    /// what `Network::start` gives it
    type Input: Hash + Clone;
    type Record;

    fn input<S: Netstack<Self>>(&mut self, input: Self::Input, netstack: &mut S);
    fn timer<S: Netstack<Self>>(&mut self, timer: Self::Timer, netstack: &mut S);
    /// the transport is done with `flow`, which this application started. a transport
    /// with acknowledgements says so when the last byte is acknowledged
    fn sent<S: Netstack<Self>>(&mut self, _flow: Flow, _netstack: &mut S) {}
    /// flow `id` from `src` has arrived in full
    fn received<S: Netstack<Self>>(&mut self, _src: HostId, _id: u32, _netstack: &mut S) {}
}

/// what an application may do during one call
pub trait Netstack<A: Application> {
    fn now(&self) -> Time;
    fn host(&self) -> HostId;
    /// hands `flow` to the transport
    fn start(&mut self, flow: Flow);
    fn timer(&mut self, delay: Duration, timer: A::Timer);
    fn record(&mut self, record: impl Fn() -> A::Record);
}

/// no application: the host starts each flow it is given, whatever became of the others
impl Application for () {
    type Timer = Infallible;
    type Input = Flow;
    type Record = Infallible;

    fn input<S: Netstack<()>>(&mut self, flow: Flow, netstack: &mut S) {
        netstack.start(flow);
    }

    fn timer<S: Netstack<()>>(&mut self, timer: Infallible, _: &mut S) {
        match timer {}
    }
}

/// one member of a ring all-reduce. in each step every member sends a chunk to the next and
/// receives one from the one before. it begins the next step `compute` after its chunk is
/// sent and the chunk for it has arrived, and step 0 when it is started
#[derive(Clone, Debug)]
pub struct RingAllReduce {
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

/// written by a member when its last step ends
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Done {
    pub steps: u32,
    /// from the start to the end of the last step
    pub took: Duration,
}

impl RingAllReduce {
    pub fn new(next: HostId, chunk: u64, steps: u32, compute: Duration) -> RingAllReduce {
        RingAllReduce {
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

    fn send<S: Netstack<RingAllReduce>>(&mut self, netstack: &mut S) {
        netstack.start(Flow {
            dst: self.next,
            id: self.step,
            size: self.chunk,
        });
    }

    /// ends the step in progress if its chunk is sent and the chunk for it is here
    fn advance<S: Netstack<RingAllReduce>>(&mut self, netstack: &mut S) {
        let Some(began) = self.began.filter(|_| !self.computing) else {
            return;
        };
        if self.step >= self.steps || self.sent <= self.step || self.arrived <= self.step {
            return;
        }
        self.step += 1;
        if self.step == self.steps {
            let (steps, took) = (self.steps, netstack.now() - began);
            return netstack.record(|| Done { steps, took });
        }
        match self.compute == Duration::ZERO {
            true => self.send(netstack),
            false => {
                self.computing = true;
                netstack.timer(self.compute, ());
            }
        }
    }
}

impl Application for RingAllReduce {
    type Timer = ();
    type Input = ();
    type Record = Done;

    fn input<S: Netstack<RingAllReduce>>(&mut self, (): (), netstack: &mut S) {
        if self.began.is_none() && self.steps > 0 {
            self.began = Some(netstack.now());
            self.send(netstack);
        }
    }

    fn timer<S: Netstack<RingAllReduce>>(&mut self, (): (), netstack: &mut S) {
        self.computing = false;
        self.send(netstack);
    }

    fn sent<S: Netstack<RingAllReduce>>(&mut self, _: Flow, netstack: &mut S) {
        self.sent += 1;
        self.advance(netstack);
    }

    fn received<S: Netstack<RingAllReduce>>(&mut self, _: HostId, _: u32, netstack: &mut S) {
        self.arrived += 1;
        self.advance(netstack);
    }
}
