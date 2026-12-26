//! the run of `Sequential`, fast, on one thread or several. it goes through the nodes in
//! passes (`plan`): a visit gives a node all the events it is sure to have, so its state is
//! in the cache for many of them, and no queue holds the events of all nodes. threads
//! exchange messages between the phases of a pass

use super::calendar::Calendar;
use super::checksum::{Checksum, Checksums};
use super::error::{InputError, Violation};
use super::events::{Arrival, Cells, Edges, Events, Key};
use super::inputs::Inputs;
use super::node::{InEdge, Node, NodeId, Outbox, OutboxOf, rank};
use super::plan::{Plan, plan};
use super::time::{Duration, Time};
use super::trace::Sink;
use std::collections::VecDeque;
use std::hash::Hash;
use std::mem;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread;

/// delivers to each node the events `Sequential` does, in the same order, with the same trace
pub struct Parallel<N: Node> {
    /// one per thread
    crews: Vec<Crew<N>>,
    /// per node: its thread, and its place there
    home: Arc<[(u32, u32)]>,
    phases: usize,
    step: u64,
    stopped: Option<Violation>,
}

/// the nodes of one thread, by place
struct Crew<N: Node> {
    nodes: Vec<N>,
    ids: Vec<NodeId>,
    inputs: Vec<VecDeque<(u64, N::Input)>>,
    out: OutboxOf<N>,
    checksums: Option<Checksums>,
    /// empty between visits
    batch: Vec<Key>,
    now: u64,
    events: u64,
    /// the first here
    violation: Option<Violation>,
}

/// how far a run has come: the pass to do, and the last time that counts, which is that of
/// the first violation if there is one
#[derive(Clone, Copy)]
struct Turn {
    pass: u64,
    until: u64,
    over: bool,
}

type Entry<N> = (u64, NodeId, <N as Node>::Record);

/// what the threads found in a pass
struct Report<N: Node> {
    /// the next pass that visits a node
    soonest: Option<u64>,
    violation: Option<Violation>,
    /// of the times that every node has passed
    records: Vec<Entry<N>>,
}

impl<N: Node> Parallel<N> {
    /// a run at time zero, on `threads` threads, one at least
    pub fn new(inputs: Inputs<N>, threads: usize) -> Parallel<N> {
        Parallel::start(inputs, threads, false)
    }

    /// the same run, hashing every event it delivers
    pub fn with_checksum(inputs: Inputs<N>, threads: usize) -> Parallel<N> {
        Parallel::start(inputs, threads, true)
    }

    fn start(inputs: Inputs<N>, threads: usize, checksum: bool) -> Parallel<N> {
        let sealed = inputs.seal();
        let threads = threads.clamp(1, sealed.nodes.len().max(1));
        let Plan {
            visits,
            phases,
            step,
            home,
        } = plan(&sealed, threads);
        let home: Arc<[(u32, u32)]> = home.into();
        let mut edges: Vec<Edges> = (0..threads).map(|_| Edges::new(home.clone())).collect();
        let mut orders = vec![Vec::new(); threads];
        let mut ids = vec![Vec::new(); threads];
        let mut by_place: Vec<u32> = (0..home.len() as u32).collect();
        by_place.sort_unstable_by_key(|node| home[*node as usize]);
        for node in &by_place {
            let (thread, _) = home[*node as usize];
            edges[thread as usize].node(sealed.from(*node));
            orders[thread as usize].push(visits[*node as usize]);
            ids[thread as usize].push(NodeId(*node));
        }
        let crew = |(((edges, order), ids), thread): (((Edges, Vec<_>), Vec<NodeId>), u32)| {
            let calendar = Calendar::new(step, phases, order);
            let cells = Cells::new(thread, threads, ids.len(), calendar);
            Crew {
                nodes: Vec::with_capacity(ids.len()),
                inputs: ids.iter().map(|_| VecDeque::new()).collect(),
                checksums: checksum.then(|| Checksums::new(ids.len())),
                ids,
                out: Outbox::new(edges, Events::Cells(cells)),
                batch: Vec::new(),
                now: 0,
                events: 0,
                violation: None,
            }
        };
        let mut crews: Vec<Crew<N>> = (edges.into_iter().zip(orders).zip(ids).zip(0..))
            .map(crew)
            .collect();
        let mut nodes: Vec<Option<N>> = sealed.nodes.into_iter().map(Some).collect();
        for node in by_place {
            let (thread, _) = home[node as usize];
            let node = nodes[node as usize].take();
            (crews[thread as usize].nodes).push(node.expect("each has one place"));
        }
        for (time, node, input) in sealed.events {
            let (thread, place) = home[node as usize];
            let crew = &mut crews[thread as usize];
            cells(&mut crew.out).expect(place, time);
            crew.inputs[place as usize].push_back((time, input));
        }
        Parallel {
            crews,
            home,
            phases,
            step,
            stopped: None,
        }
    }

    /// one more input event, later than all that has happened. the same as if it had been
    /// given at the start, after the others of its node at that time.
    ///
    /// a fabric is brought up to 10 us once, and copied for what follows:
    /// ```
    /// use margay::kernel::{Duration, Parallel, Time};
    /// use margay::model::presets::ieee_802_3dj_2026::ethernet;
    /// use margay::model::{Flow, Input, Network, OpenLoop, Queue, cable};
    ///
    /// let mut network = Network::new(1);
    /// let switch = network.switch(Duration::from_ns(250));
    /// let queues = [Queue::new(1 << 24)];
    /// let hosts = [(); 3].map(|()| {
    ///     let nic = OpenLoop::new(4_096, 100, 0, false);
    ///     let link = ethernet(800, cable(2));
    ///     network.host(switch, link, (&queues, &queues), nic, ()).unwrap()
    /// });
    /// let flow = |id| Flow { dst: hosts[0], id, size: 4_000_000 };
    /// network.start(Time::ZERO, hosts[1], flow(1)).unwrap();
    /// let (inputs, nodes) = network.build().unwrap();
    /// let mut alone = Parallel::new(inputs, 1);
    /// let now = Time::ZERO + Duration::from_us(10);
    /// alone.run(now, &mut ()).unwrap();
    ///
    /// let mut both = alone.clone();
    /// let node = nodes.hosts[hosts[2].0 as usize];
    /// both.event(now + Duration::from_ns(1), node, Input::App(flow(2))).unwrap();
    /// alone.run(Time::MAX, &mut ()).unwrap();
    /// both.run(Time::MAX, &mut ()).unwrap();
    /// assert!(both.now() > alone.now());
    /// ```
    pub fn event(&mut self, time: Time, node: NodeId, input: N::Input) -> Result<(), InputError> {
        let home = self.home.get(node.0 as usize);
        let (thread, place) = *home.ok_or(InputError::NoSuchNode(node))?;
        if self.events() > 0 && time <= self.now() {
            return Err(InputError::Past(time));
        }
        let crew = &mut self.crews[thread as usize];
        let (inputs, time) = (&mut crew.inputs[place as usize], time.as_ps());
        let at = inputs.partition_point(|(other, _)| *other <= time);
        inputs.insert(at, (time, input));
        cells(&mut crew.out).expect(place, time);
        Ok(())
    }

    /// time of the last event delivered
    pub fn now(&self) -> Time {
        let latest = self.crews.iter().map(|crew| crew.now).max();
        Time::from_ps(latest.unwrap_or(0))
    }

    /// time of the next event
    pub fn next_event(&self) -> Option<Time> {
        let least = self.crews.iter().filter_map(Crew::least).min();
        least.map(Time::from_ps)
    }

    pub fn events(&self) -> u64 {
        self.crews.iter().map(|crew| crew.events).sum()
    }

    pub fn node(&self, id: NodeId) -> &N {
        let (thread, place) = self.home[id.0 as usize];
        &self.crews[thread as usize].nodes[place as usize]
    }

    /// in the order added
    pub fn nodes(&self) -> impl Iterator<Item = &N> {
        (0..self.home.len() as u32).map(|id| self.node(NodeId(id)))
    }

    /// `None` unless made by `with_checksum`
    pub fn checksum(&self) -> Option<Checksum> {
        let chain = |(thread, place): &(u32, u32)| {
            let checksums = self.crews[*thread as usize].checksums.as_ref()?;
            Some(checksums.chains()[*place as usize])
        };
        let chains = self.home.iter().map(chain).collect::<Option<Vec<u64>>>()?;
        self.crews[0].checksums.as_ref()?;
        Some(Checksums::total(chains))
    }

    pub fn threads(&self) -> usize {
        self.crews.len()
    }

    /// parts of a pass, between which threads exchange messages
    pub fn phases(&self) -> usize {
        self.phases
    }

    /// the simulated time that a pass takes every node further
    pub fn lookahead(&self) -> Duration {
        Duration::from_ps(self.step)
    }
}

impl<N: Node> Parallel<N>
where
    N: Send,
    N::Message: Send,
    N::Timer: Send,
    N::Input: Send,
    N::Record: Send,
{
    /// delivers every event up to and including `until`
    pub fn run(&mut self, until: Time, sink: &mut impl Sink<N::Record>) -> Result<(), Violation> {
        if let Some(violation) = self.stopped {
            return Err(violation);
        }
        let Some(first) = self.next_event().filter(|first| *first <= until) else {
            return Ok(());
        };
        for crew in &mut self.crews {
            crew.out.recording = sink.keeps();
            cells(&mut crew.out).restart(first.as_ps());
        }
        let turn = Turn {
            pass: 0,
            until: until.as_ps(),
            over: false,
        };
        let mut report = Report::new();
        match &mut self.crews[..] {
            [crew] => crew.alone(turn, self.phases, &mut report, sink),
            crews => together(crews, turn, self.phases, &mut report, sink),
        }
        for crew in &mut self.crews {
            report.records.append(&mut crew.out.records);
        }
        report.write(sink);
        self.stopped = report.violation;
        self.stopped.map_or(Ok(()), Err)
    }
}

/// a copy goes on as the run would
impl<N: Node + Clone> Clone for Parallel<N>
where
    N::Message: Clone,
    N::Timer: Clone,
    N::Input: Clone,
{
    fn clone(&self) -> Parallel<N> {
        let crew = |crew: &Crew<N>| Crew {
            nodes: crew.nodes.clone(),
            ids: crew.ids.clone(),
            inputs: crew.inputs.clone(),
            out: crew.out.copy(),
            checksums: crew.checksums.clone(),
            batch: Vec::new(),
            now: crew.now,
            events: crew.events,
            violation: crew.violation,
        };
        Parallel {
            crews: self.crews.iter().map(crew).collect(),
            home: self.home.clone(),
            phases: self.phases,
            step: self.step,
            stopped: self.stopped,
        }
    }
}

fn cells<M, T, R>(out: &mut Outbox<M, T, R>) -> &mut Cells<M, T> {
    match &mut out.events {
        Events::Cells(cells) => cells,
        Events::Queue(_) => unreachable!("made with cells"),
    }
}

impl<N: Node> Crew<N> {
    fn least(&self) -> Option<u64> {
        match &self.out.events {
            Events::Cells(cells) => cells.least(),
            Events::Queue(_) => None,
        }
    }

    /// every node on this thread
    fn alone(
        &mut self,
        mut turn: Turn,
        phases: usize,
        report: &mut Report<N>,
        sink: &mut impl Sink<N::Record>,
    ) {
        while !turn.over {
            cells(&mut self.out).calendar.turn(turn.pass);
            for phase in 0..phases as u32 {
                self.visit_all(phase, turn);
            }
            self.report(turn, report);
            turn = self.next(turn, report);
            report.write(sink);
        }
    }

    /// one of several threads. thread 0 decides what follows each pass
    fn beside(
        &mut self,
        thread: usize,
        phases: usize,
        shared: &Shared<N>,
        mut decide: impl FnMut(&mut Crew<N>, Turn, &mut Report<N>) -> Turn,
    ) {
        let _lost = Lost(&shared.barrier);
        loop {
            let turn = *lock(&shared.turn);
            if turn.over {
                return;
            }
            cells(&mut self.out).calendar.turn(turn.pass);
            for phase in 0..phases as u32 {
                self.visit_all(phase, turn);
                self.post(thread, shared);
                if !shared.barrier.wait() {
                    return;
                }
                self.collect(thread, shared);
            }
            self.report(turn, &mut lock(&shared.report));
            if !shared.barrier.wait() {
                return;
            }
            if thread == 0 {
                let next = decide(self, turn, &mut lock(&shared.report));
                *lock(&shared.turn) = next;
            }
            if !shared.barrier.wait() {
                return;
            }
        }
    }

    /// hands over the messages for nodes of other threads
    fn post(&mut self, thread: usize, shared: &Shared<N>) {
        let away = cells(&mut self.out).away.iter_mut().enumerate();
        for (to, messages) in away.filter(|(_, messages)| !messages.is_empty()) {
            let mut mail = lock(&shared.mail[to * shared.threads + thread]);
            match mail.is_empty() {
                true => mem::swap(&mut *mail, messages),
                false => mail.append(messages),
            }
        }
    }

    /// takes in what other threads have posted for this one
    fn collect(&mut self, thread: usize, shared: &Shared<N>) {
        let cells = cells(&mut self.out);
        for mail in &shared.mail[thread * shared.threads..][..shared.threads] {
            for (arrival, message) in lock(mail).drain(..) {
                cells.message(&arrival, message);
            }
        }
    }

    fn visit_all(&mut self, phase: u32, turn: Turn) {
        let mut from = 0;
        while let Some(place) = cells(&mut self.out).calendar.visit(phase, from) {
            from = place + 1;
            let cells = cells(&mut self.out);
            if cells.is_listed(place, turn.pass) {
                let limit = cells.calendar.limit(place, turn.pass);
                self.visit(place, limit.min(turn.until));
            }
        }
    }

    /// gives the node its events up to and including `limit`
    fn visit(&mut self, place: u32, limit: u64) {
        let at = place as usize;
        let Crew {
            nodes,
            ids,
            inputs,
            out,
            checksums,
            batch,
            ..
        } = self;
        let (node, id, inputs) = (&mut nodes[at], ids[at], &mut inputs[at]);
        cells(out).open(place, limit, batch);
        let mut messages = batch.iter().copied().peekable();
        loop {
            let times = [
                inputs.front().map(|(time, _)| *time),
                cells(out).next_timer(place),
                messages.peek().map(|(time, _)| *time),
            ];
            let Some((time, source)) = least(times).filter(|(time, _)| *time <= limit) else {
                break;
            };
            let written = out.records.len();
            out.begin(time, id, place);
            let now = Time::from_ps(time);
            match source {
                INPUT => {
                    let (_, input) = inputs.pop_front().expect("it is the least");
                    note(checksums, at, (time, rank::INPUT), &input);
                    node.input(now, input, out);
                }
                TIMER => {
                    let timer = cells(out).pop_timer(place).expect("it is the least");
                    note(checksums, at, (time, rank::TIMER), &timer);
                    node.timer(now, timer, out);
                }
                _ => {
                    let key = messages.next().expect("it is the least");
                    let rank = (key.1 >> 32) as u32;
                    let message = cells(out).take(place, key).expect("one for each key");
                    note(checksums, at, (time, rank), &message);
                    node.message(now, InEdge(rank - rank::EDGES), message, out);
                }
            }
            self.now = self.now.max(time);
            self.events += 1;
            if let Some(rule) = out.broken.take() {
                // Sequential stops here: what this event wrote is no part of the trace
                out.records.truncate(written);
                let violation = Violation {
                    time: now,
                    node: id,
                    rule,
                };
                self.violation = first(self.violation, Some(violation));
                cells(out).silence(place);
                inputs.clear();
                break;
            }
        }
        cells(out).close(place, inputs.front().map(|(time, _)| *time));
    }

    /// adds what this thread found in the pass
    fn report(&mut self, turn: Turn, report: &mut Report<N>) {
        let calendar = &cells(&mut self.out).calendar;
        let covered = calendar.covered(turn.pass);
        let soonest = calendar.soonest(turn.pass + 1);
        report.soonest = report.soonest.into_iter().chain(soonest).min();
        report.violation = first(report.violation, self.violation);
        if let Some(covered) = covered {
            let passed = |entry: &mut Entry<N>| entry.0 <= covered;
            (report.records).extend(self.out.records.extract_if(.., passed));
        }
    }

    /// what follows the pass, from the reports of all threads
    fn next(&mut self, turn: Turn, report: &mut Report<N>) -> Turn {
        let calendar = &cells(&mut self.out).calendar;
        let covered = |pass| calendar.covered(pass);
        let until = (report.violation).map_or(turn.until, |violation| {
            turn.until.min(violation.time.as_ps())
        });
        let soonest = report.soonest.take();
        let next = soonest.filter(|pass| covered(pass - 1) < Some(until));
        Turn {
            pass: next.unwrap_or(turn.pass),
            until,
            over: next.is_none(),
        }
    }
}

/// sources of a node's events, in the order in which it gets those of one time
const INPUT: usize = 0;
const TIMER: usize = 1;

/// the least of the next times of the sources, and which source has it
#[inline(always)]
fn least(times: [Option<u64>; 3]) -> Option<(u64, usize)> {
    let mut least = None::<(u64, usize)>;
    for (source, time) in times.into_iter().enumerate() {
        if let Some(time) = time
            && least.is_none_or(|(least, _)| time < least)
        {
            least = Some((time, source));
        }
    }
    least
}

#[inline(always)]
fn note(
    checksums: &mut Option<Checksums>,
    place: usize,
    (time, rank): (u64, u32),
    event: &impl Hash,
) {
    if let Some(checksums) = checksums {
        checksums.event(place, time, rank, event);
    }
}

/// the one `Sequential` meets first
fn first(a: Option<Violation>, b: Option<Violation>) -> Option<Violation> {
    let when = |violation: &Violation| (violation.time, violation.node);
    a.into_iter().chain(b).min_by_key(when)
}

impl<N: Node> Report<N> {
    fn new() -> Report<N> {
        Report {
            soonest: None,
            violation: None,
            records: Vec::new(),
        }
    }

    /// hands the records to `sink` in the order of `Sequential`, up to the violation
    fn write(&mut self, sink: &mut impl Sink<N::Record>) {
        // stable: the records of a node are from one thread, in order
        self.records.sort_by_key(|(time, node, _)| (*time, *node));
        let end = (self.violation).map(|violation| (violation.time.as_ps(), violation.node));
        for (time, node, record) in self.records.drain(..) {
            if end.is_none_or(|end| (time, node) <= end) {
                sink.record(Time::from_ps(time), node, record);
            }
        }
    }
}

type Mail<N> = Vec<(Arrival, <N as Node>::Message)>;

struct Shared<N: Node> {
    threads: usize,
    barrier: Barrier,
    /// from thread `f` to thread `t`: `mail[t * threads + f]`
    mail: Vec<Mutex<Mail<N>>>,
    turn: Mutex<Turn>,
    report: Mutex<Report<N>>,
}

/// a thread for each crew. this one has the first
fn together<N>(
    crews: &mut [Crew<N>],
    turn: Turn,
    phases: usize,
    report: &mut Report<N>,
    sink: &mut impl Sink<N::Record>,
) where
    N: Node + Send,
    N::Message: Send,
    N::Timer: Send,
    N::Input: Send,
    N::Record: Send,
{
    let threads = crews.len();
    let shared = Shared {
        threads,
        barrier: Barrier::new(threads),
        mail: (0..threads * threads)
            .map(|_| Mutex::new(Vec::new()))
            .collect(),
        turn: Mutex::new(turn),
        report: Mutex::new(Report::new()),
    };
    thread::scope(|scope| {
        let (first, others) = crews.split_first_mut().expect("two crews or more");
        for (thread, crew) in (1..).zip(others) {
            let shared = &shared;
            scope.spawn(move || {
                crew.beside(thread, phases, shared, |_, turn, _| turn);
            });
        }
        first.beside(0, phases, &shared, |crew, turn, report| {
            let next = crew.next(turn, report);
            report.write(sink);
            next
        });
    });
    *report = shared
        .report
        .into_inner()
        .unwrap_or_else(PoisonError::into_inner);
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// where threads wait for each other. a phase takes microseconds, so they do not sleep
struct Barrier {
    threads: usize,
    here: AtomicUsize,
    round: AtomicUsize,
    /// a thread panicked and will not come
    lost: AtomicBool,
}

impl Barrier {
    fn new(threads: usize) -> Barrier {
        Barrier {
            threads,
            here: AtomicUsize::new(0),
            round: AtomicUsize::new(0),
            lost: AtomicBool::new(false),
        }
    }

    /// returns once every thread has called it. false if one will not
    fn wait(&self) -> bool {
        let round = self.round.load(Ordering::Acquire);
        if self.here.fetch_add(1, Ordering::AcqRel) + 1 == self.threads {
            self.here.store(0, Ordering::Relaxed);
            self.round.store(round.wrapping_add(1), Ordering::Release);
        }
        let mut turns = 0u32;
        while self.round.load(Ordering::Acquire) == round {
            if self.lost.load(Ordering::Relaxed) {
                return false;
            }
            // more threads than cores: let another run
            turns = turns.saturating_add(1);
            match turns < 64 {
                true => std::hint::spin_loop(),
                false => thread::yield_now(),
            }
        }
        !self.lost.load(Ordering::Relaxed)
    }
}

/// releases the others when its thread panics
struct Lost<'a>(&'a Barrier);

impl Drop for Lost<'_> {
    fn drop(&mut self) {
        if thread::panicking() {
            self.0.lost.store(true, Ordering::Relaxed);
        }
    }
}
