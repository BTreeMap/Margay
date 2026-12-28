//! the run of `Sequential`, fast, on one thread or several. it goes through the nodes in
//! passes (`plan`): a visit gives a node all that it is sure to have for some time, so its
//! state is in the cache for many events, and no queue holds the events of all nodes. threads
//! exchange messages between the phases of a pass

use super::bounds::END;
use super::calendar::Calendar;
use super::cells::{Cells, NEVER};
use super::checksum::{Checksum, Checksums};
use super::edges::Edges;
use super::error::{InputError, Rule, Violation};
use super::inbox::{Inbox, Order as InOrder};
use super::inputs::{Inputs, instant, own_parts};
use super::node::{At, Away, Entry, Mail, Node, NodeId, Outbox, OutboxOf, Part};
use super::plan::{Plan, plan};
use super::time::{Duration, Time};
use super::trace::Sink;
use std::collections::VecDeque;
use std::mem;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread;

/// gives each node what `Sequential` gives it, in the same order, and has the same trace
pub struct Parallel<N: Node> {
    /// one per thread
    crews: Vec<Crew<N>>,
    /// per part: its thread, and its place there. those of a node next to each other
    home: Arc<[(u32, u32)]>,
    /// per node, its first part
    first: Arc<[u32]>,
    phases: usize,
    step: u64,
    stopped: Option<Violation>,
}

/// the nodes of one thread
struct Crew<N: Node> {
    nodes: Vec<N>,
    /// by place
    seats: Vec<Seat<N>>,
    out: OutboxOf<N>,
    checksums: Option<Checksums>,
    /// for its memory
    order: InOrder,
    /// the first here
    broken: Option<Broken>,
}

/// a violation, with its part
type Broken = (u64, Part, Rule);

/// a part, and what a visit needs beside what is to come to it
struct Seat<N: Node> {
    /// which of `Crew::nodes`
    node: u32,
    /// how many edges lead to that
    fan_in: u32,
    at: At,
    /// those not yet given, and the time of the first. `NEVER`: none
    inputs: VecDeque<(u64, N::Input)>,
    input: u64,
}

impl<N: Node> Seat<N> {
    /// later ones after those of the same time
    fn expect(&mut self, time: u64, input: N::Input) {
        let at = self.inputs.partition_point(|(other, _)| *other <= time);
        self.inputs.insert(at, (time, input));
        self.input = time.min(self.input);
    }
}

/// how far a run has come: the pass to do, and the last time that counts, which is that of
/// the first violation if there is one
#[derive(Clone, Copy)]
struct Turn {
    pass: u64,
    until: u64,
    over: bool,
}

/// what the threads found in a pass
struct Report<N: Node> {
    /// the next pass that has a visit
    soonest: Option<u64>,
    broken: Option<Broken>,
    /// of the times that every part has passed
    records: Vec<Entry<N::Record>>,
}

impl<N: Node> Parallel<N> {
    /// a run at time zero, on `threads` threads, one at least
    pub fn new(inputs: Inputs<N>, threads: usize) -> Parallel<N> {
        Parallel::start(inputs, threads, false)
    }

    /// the same run, hashing all that the nodes are given
    pub fn with_checksum(inputs: Inputs<N>, threads: usize) -> Parallel<N> {
        Parallel::start(inputs, threads, true)
    }

    fn start(inputs: Inputs<N>, threads: usize, checksum: bool) -> Parallel<N> {
        let mut sealed = inputs.seal();
        let count = sealed.nodes.len();
        let threads = threads.clamp(1, count.max(1));
        let plan = plan(&sealed, threads);
        assert!(
            plan.is_safe(&sealed),
            "with this plan a message can come late"
        );
        let Plan {
            visits,
            phases,
            step,
            ahead,
            home,
        } = plan;
        let home: Arc<[(u32, u32)]> = home.into();
        let last = visits.iter().map(|visit| visit.lag).max().unwrap_or(0);
        let mut by_place: Vec<u32> = (0..home.len() as u32).collect();
        by_place.sort_unstable_by_key(|part| home[*part as usize]);
        let mut first = Vec::with_capacity(count);
        first.extend(
            (0..)
                .zip(&sealed.parts)
                .filter_map(|(at, part)| (part.number == 0).then_some(at)),
        );
        let mut nodes: Vec<Option<N>> = sealed.nodes.drain(..).map(Some).collect();
        // by node, once it has one: its place among those of its thread, and where its edges begin
        let mut own: Vec<Option<(u32, u32)>> = vec![None; count];
        let crew = |thread: u32| {
            let (mut edges, mut here, mut seats) = (Edges::default(), Vec::new(), Vec::new());
            let (mut order, mut far) = (Vec::new(), Vec::new());
            let is_here = |part: &&u32| home[**part as usize].0 == thread;
            for part in by_place.iter().filter(is_here) {
                let (at, this) = (*part as usize, sealed.parts[*part as usize]);
                let node = this.node.0 as usize;
                let (place, own) = *own[node].get_or_insert_with(|| {
                    here.extend(nodes[node].take());
                    (
                        here.len() as u32 - 1,
                        edges.node(sealed.edges(this.node), &home),
                    )
                });
                order.push(visits[at]);
                far.push(ahead[at]);
                seats.push(Seat {
                    node: place,
                    fan_in: sealed.fan_in[node],
                    at: At {
                        part: this,
                        place: home[at].1,
                        next: sealed.next(*part).map(|next| home[next as usize].1),
                        edges: own,
                    },
                    inputs: VecDeque::new(),
                    input: NEVER,
                });
            }
            let calendar = Calendar::new((step, last), phases, order);
            let cells = Cells::new(thread, calendar, &far);
            let away = Away::Threads((0..threads).map(|_| Vec::new()).collect());
            Crew {
                nodes: here,
                checksums: checksum.then(|| Checksums::new(seats.len())),
                seats,
                out: Outbox::new(edges, cells, away),
                order: InOrder::default(),
                broken: None,
            }
        };
        let mut crews: Vec<Crew<N>> = (0..threads as u32).map(crew).collect();
        for (time, part, input) in sealed.events {
            let (thread, place) = home[part as usize];
            let crew = &mut crews[thread as usize];
            crew.out.cells.expect(place, time);
            crew.seats[place as usize].expect(time, input);
        }
        Parallel {
            crews,
            home,
            first: first.into(),
            phases,
            step,
            stopped: None,
        }
    }

    /// one more input, later than all that has happened. the same as if it had been given at
    /// the start, after the others of its node at that time.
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
        let parts = own_parts(&self.first, self.home.len(), node)?;
        let number = self.node(node).part(&input);
        let part = parts.clone().nth(number as usize);
        let part = part.ok_or(InputError::NoSuchPart(Part { node, number }))?;
        let (thread, place) = self.home[part];
        if self.events() > 0 && time <= self.now() {
            return Err(InputError::Past(time));
        }
        let time = instant(time)?;
        let crew = &mut self.crews[thread as usize];
        crew.seats[place as usize].expect(time, input);
        crew.out.cells.expect(place, time);
        Ok(())
    }

    /// time of the last event
    pub fn now(&self) -> Time {
        let latest = self.crews.iter().map(|crew| crew.out.last).max();
        Time::from_ps(latest.unwrap_or(0))
    }

    /// time of the next event
    pub fn next_event(&self) -> Option<Time> {
        let least = self.crews.iter().filter_map(Crew::least).min();
        least.map(Time::from_ps)
    }

    /// inputs and messages that nodes were given, and what they did beside that
    pub fn events(&self) -> u64 {
        self.crews.iter().map(|crew| crew.out.events).sum()
    }

    pub fn node(&self, id: NodeId) -> &N {
        let (thread, place) = self.home[self.first[id.0 as usize] as usize];
        let crew = &self.crews[thread as usize];
        &crew.nodes[crew.seats[place as usize].node as usize]
    }

    /// in the order added
    pub fn nodes(&self) -> impl Iterator<Item = &N> {
        (0..self.first.len() as u32).map(|id| self.node(NodeId(id)))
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

    /// the simulated time that a pass takes every part further
    pub fn lookahead(&self) -> Duration {
        Duration::from_ps(self.step)
    }
}

impl<N: Node> Parallel<N>
where
    N: Send,
    N::Message: Send,
    N::Body: Send,
    N::Input: Send,
    N::Record: Send,
{
    /// does all that is due up to and including `until`
    pub fn run(&mut self, until: Time, sink: &mut impl Sink<N::Record>) -> Result<(), Violation> {
        if let Some(violation) = self.stopped {
            return Err(violation);
        }
        let Some(first) = self.next_event().filter(|first| *first <= until) else {
            return Ok(());
        };
        for crew in &mut self.crews {
            crew.out.recording = sink.keeps();
            crew.out.cells.restart(first.as_ps());
            crew.out.edges.restart();
        }
        let turn = Turn {
            pass: 0,
            until: until.as_ps().min(END - 1),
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
        self.stopped = report.broken.map(|(time, part, rule)| Violation {
            time: Time::from_ps(time),
            node: part.node,
            rule,
        });
        self.stopped.map_or(Ok(()), Err)
    }
}

/// a copy goes on as the run would
impl<N: Node + Clone> Clone for Parallel<N>
where
    N::Body: Clone,
    N::Input: Clone,
{
    fn clone(&self) -> Parallel<N> {
        let seat = |seat: &Seat<N>| Seat {
            inputs: seat.inputs.clone(),
            ..*seat
        };
        let crew = |crew: &Crew<N>| Crew {
            nodes: crew.nodes.clone(),
            seats: crew.seats.iter().map(seat).collect(),
            out: crew.out.copy(),
            checksums: crew.checksums.clone(),
            order: InOrder::default(),
            broken: crew.broken,
        };
        Parallel {
            crews: self.crews.iter().map(crew).collect(),
            home: self.home.clone(),
            first: self.first.clone(),
            phases: self.phases,
            step: self.step,
            stopped: self.stopped,
        }
    }
}

impl<N: Node> Crew<N> {
    fn least(&self) -> Option<u64> {
        self.out.cells.least()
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
            self.out.cells.turn(turn.pass);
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
            self.out.cells.turn(turn.pass);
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
        let Away::Threads(threads) = &mut self.out.away else {
            return;
        };
        let away = threads.iter_mut().enumerate();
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
        for mail in &shared.mail[thread * shared.threads..][..shared.threads] {
            for (place, mut item, body) in lock(mail).drain(..) {
                item.body = body.map(|body| self.out.bodies.put(body));
                self.out.cells.push(place, item);
            }
        }
    }

    fn visit_all(&mut self, phase: u32, turn: Turn) {
        let mut from = 0;
        while let Some(place) = self.out.cells.calendar.visit(phase, from) {
            from = place + 1;
            self.visit(place, turn.until);
        }
    }

    /// has a part do all that is due in the pass in progress, up to and including `until`
    #[inline(always)]
    fn visit(&mut self, place: u32, until: u64) {
        let Crew {
            nodes,
            seats,
            out,
            checksums,
            order,
            broken,
        } = self;
        let at = place as usize;
        let seat = &mut seats[at];
        let Some(((from, limit), mut items)) = out.cells.open(place, until) else {
            return;
        };
        let (inputs, given) = (&mut seat.inputs, (&mut items[..], seat.fan_in));
        let (part, times) = (seat.at.part.number, (from, limit));
        let mut inbox = Inbox::new(part, times, (inputs, seat.input), given, order);
        let (came, last) = inbox.note((checksums, at), &out.bodies);
        out.came(last, came);
        out.begin(from, seat.at);
        let next = nodes[seat.node as usize].visit(&mut inbox, out).as_ps();
        if let Some((time, rule)) = out.broken.take() {
            *broken = first(*broken, Some((time, seat.at.part, rule)));
            out.cells.silence(place);
            seat.inputs.clear();
            seat.input = NEVER;
            return;
        }
        assert!(
            inbox.is_empty() && next > limit,
            "a node does all that is due"
        );
        if seat.input <= limit {
            seat.input = seat.inputs.front().map_or(NEVER, |(time, _)| *time);
        }
        out.cells.close(place, next.min(seat.input), items);
    }

    /// adds what this thread found in the pass
    fn report(&mut self, turn: Turn, report: &mut Report<N>) {
        let cells = &self.out.cells;
        let covered = cells.calendar.bounds.covered(turn.pass);
        let soonest = cells.soonest(turn.pass + 1);
        report.soonest = report.soonest.into_iter().chain(soonest).min();
        report.broken = first(report.broken, self.broken);
        if let Some(covered) = covered {
            let passed = |entry: &mut Entry<N::Record>| entry.0 <= covered;
            (report.records).extend(self.out.records.extract_if(.., passed));
        }
    }

    /// what follows the pass, from the reports of all threads
    fn next(&mut self, turn: Turn, report: &mut Report<N>) -> Turn {
        let bounds = self.out.cells.calendar.bounds;
        let until = (report.broken).map_or(turn.until, |(time, ..)| turn.until.min(time));
        let soonest = report.soonest.take();
        let next = soonest.filter(|pass| bounds.covered(pass - 1) < Some(until));
        Turn {
            pass: next.unwrap_or(turn.pass),
            until,
            over: next.is_none(),
        }
    }
}

/// the one `Sequential` meets first
fn first(a: Option<Broken>, b: Option<Broken>) -> Option<Broken> {
    a.into_iter()
        .chain(b)
        .min_by_key(|(time, part, _)| (*time, *part))
}

impl<N: Node> Report<N> {
    fn new() -> Report<N> {
        Report {
            soonest: None,
            broken: None,
            records: Vec::new(),
        }
    }

    /// hands the records to `sink` in the order of `Sequential`, those before the violation
    fn write(&mut self, sink: &mut impl Sink<N::Record>) {
        // stable: the records of a part are from one thread, those of a lane in order
        self.records
            .sort_by_key(|(time, part, lane, _)| (*time, *part, *lane));
        let end = self.broken.map(|(time, part, _)| (time, part));
        for (time, part, _, record) in self.records.drain(..) {
            if end.is_none_or(|end| (time, part) < end) {
                sink.record(Time::from_ps(time), part.node, record);
            }
        }
    }
}

type MailOf<N> = Vec<Mail<<N as Node>::Message, <N as Node>::Body>>;

struct Shared<N: Node> {
    threads: usize,
    barrier: Barrier,
    /// from thread `f` to thread `t`: `mail[t * threads + f]`
    mail: Vec<Mutex<MailOf<N>>>,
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
    N::Body: Send,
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
