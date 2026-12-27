//! an application whose decisions are made on the other side of the interface

use margay::kernel::{Duration, Time};
use margay::model::{Application, Flow, Host, HostId};
use std::collections::{BTreeMap, VecDeque};
use std::convert::Infallible;
use std::ffi::c_void;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

/// a function to call, with what it is to be given
#[derive(Clone, Copy, Hash)]
pub struct Call {
    function: extern "C" fn(*mut c_void),
    context: *mut c_void,
}

/// what tells of arrivals
#[derive(Clone, Copy)]
pub struct Received {
    pub received: extern "C" fn(*mut c_void, u32, u32, u32),
    pub context: *mut c_void,
}

// the kernel asks for `Send`, as a run may have more threads. here it has one, which is that of
// the caller
unsafe impl Send for Call {}
unsafe impl Send for Received {}

impl Call {
    pub fn new(function: extern "C" fn(*mut c_void), context: *mut c_void) -> Call {
        Call { function, context }
    }
}

#[derive(Clone, Copy, Hash)]
pub enum Command {
    Send {
        dst: u32,
        id: u32,
        bytes: u64,
        /// once it is sent
        call: Call,
    },
    After(Duration, Call),
}

/// where the two sides meet. the other side names a host by its place among the hosts of the
/// topology
pub struct Desk {
    /// of the call in progress, or the last
    pub now: Time,
    host: u32,
    /// what the call in progress has asked for
    commands: VecDeque<Command>,
    /// by place: flows that the host has started
    flows: Vec<u32>,
    /// flows of all hosts that are not acknowledged
    pub open: u64,
    /// by place, and by `HostId`
    hosts: Vec<HostId>,
    places: Vec<u32>,
    pub received: Option<Received>,
}

pub type Shared = Arc<Mutex<Desk>>;

/// never held while a function of the other side runs, which may come back for it
pub fn lock(desk: &Shared) -> MutexGuard<'_, Desk> {
    desk.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Desk {
    pub fn new() -> Shared {
        Arc::new(Mutex::new(Desk {
            now: Time::ZERO,
            host: 0,
            commands: VecDeque::new(),
            flows: Vec::new(),
            open: 0,
            hosts: Vec::new(),
            places: Vec::new(),
            received: None,
        }))
    }

    /// once they are known, before the run
    pub fn set_hosts(&mut self, hosts: Vec<HostId>) {
        self.flows = vec![0; hosts.len()];
        self.places = vec![0; hosts.len()];
        for (place, host) in (0..).zip(&hosts) {
            self.places[host.0 as usize] = place;
        }
        self.hosts = hosts;
    }

    pub fn next_flow(&mut self, host: u32) -> Option<u32> {
        let flows = self.flows.get_mut(host as usize)?;
        *flows += 1;
        Some(*flows - 1)
    }

    /// what is asked for in a call at `host`
    pub fn push(desk: &Shared, host: u32, command: Command) -> Result<(), String> {
        let mut desk = lock(desk);
        if desk.host != host {
            return Err(format!("host {host} asked for in a call at {}", desk.host));
        }
        desk.commands.push_back(command);
        Ok(())
    }
}

#[derive(Clone)]
pub struct Caller {
    desk: Shared,
    /// by flow: what to call once it is sent
    sent: BTreeMap<u32, Call>,
}

impl Caller {
    pub fn new(desk: &Shared) -> Caller {
        Caller {
            desk: desk.clone(),
            sent: BTreeMap::new(),
        }
    }

    /// calls `function`, then does what was asked for in the call, and in the calls that
    /// follow from it at once
    fn call<H: Host<Caller>>(&mut self, host: &mut H, function: impl FnOnce()) {
        {
            let mut desk = lock(&self.desk);
            (desk.now, desk.host) = (host.now(), desk.places[host.id().0 as usize]);
        }
        function();
        loop {
            // not in the condition: the lock would be held for the whole pass
            let command = lock(&self.desk).commands.pop_front();
            match command {
                Some(command) => self.act(host, command),
                None => return,
            }
        }
    }

    fn act<H: Host<Caller>>(&mut self, host: &mut H, command: Command) {
        match command {
            Command::Send {
                dst,
                id,
                bytes,
                call,
            } => {
                self.sent.insert(id, call);
                let dst = {
                    let mut desk = lock(&self.desk);
                    desk.open += 1;
                    desk.hosts[dst as usize]
                };
                let size = bytes;
                host.start(Flow { dst, id, size });
            }
            // the kernel has no timer without a delay
            Command::After(Duration::ZERO, call) => (call.function)(call.context),
            Command::After(delay, call) => host.timer(delay, call),
        }
    }
}

impl Application for Caller {
    type Timer = Call;
    type Input = Command;
    type Record = Infallible;

    fn input<H: Host<Caller>>(&mut self, command: Command, host: &mut H) {
        lock(&self.desk).commands.push_back(command);
        self.call(host, || {});
    }

    fn timer<H: Host<Caller>>(&mut self, call: Call, host: &mut H) {
        self.call(host, || (call.function)(call.context));
    }

    fn sent<H: Host<Caller>>(&mut self, flow: Flow, host: &mut H) {
        if let Some(call) = self.sent.remove(&flow.id) {
            lock(&self.desk).open -= 1;
            self.call(host, || (call.function)(call.context));
        }
    }

    fn received<H: Host<Caller>>(&mut self, src: HostId, id: u32, host: &mut H) {
        let (received, at, from) = {
            let desk = lock(&self.desk);
            let place = |host: HostId| desk.places[host.0 as usize];
            (desk.received, place(host.id()), place(src))
        };
        if let Some(Received { received, context }) = received {
            self.call(host, || received(context, at, from, id));
        }
    }
}
