//! the run of `Sequential`, fast, on one thread or several. it goes through the nodes in
//! passes (`plan`): a visit gives a node all that it is sure to have for some time, so its
//! state is in the cache for many events, and no queue holds the events of all nodes. threads
//! meet at the beginning of each phase of a pass, and hand over the lists of messages that are
//! due in it

use super::bounds::{Bounds, END};
use super::calendar::Calendar;
use super::cells::{Cells, Mail, NEVER, Visit};
use super::checksum::{Checksum, Checksums};
use super::edges::Edges;
use super::error::{InputError, Rule, Violation};
use super::inbox::{Inbox, Order as InOrder, Ties};
use super::inputs::{Inputs, instant, meant, own_parts};
use super::node::{At, Entry, Node, NodeId, Outbox, OutboxOf, Part};
use super::plan::{Plan, plan};
use super::time::{Duration, Time};
use super::trace::Sink;
use std::collections::{BTreeMap, VecDeque};
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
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
    /// the run has done all that was due before this time
    begun: u64,
    stopped: Option<Violation>,
}

/// the nodes of one thread
struct Crew<N: Node> {
    nodes: Vec<N>,
    /// by place
    seats: Vec<Seat<N>>,
    /// the parts of other threads that these send to, by place, where those of this one end:
    /// thread and place there
    away: Vec<(u32, u32)>,
    out: OutboxOf<N>,
    checksums: Option<Checksums>,
    seed: u64,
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

/// how far a run has come, the same for all threads: the pass to do, none if it is over, and
/// the last time that counts, which is that of the first violation if there is one
#[derive(Clone, Copy)]
struct Turn {
    pass: Option<u64>,
    until: u64,
}

impl Turn {
    /// what follows the reports of all threads
    fn next<N: Node>(self, bounds: Bounds, report: &mut Report<N>) -> Turn {
        let until = (report.broken).map_or(self.until, |(time, ..)| self.until.min(time));
        Turn::new(report.soonest.take(), until, bounds)
    }

    /// `soonest`: the first pass with something to do, which may all be later than `until`
    fn new(soonest: Option<u64>, until: u64, bounds: Bounds) -> Turn {
        let is_due =
            |pass: &u64| pass.checked_sub(1).and_then(|last| bounds.covered(last)) < Some(until);
        Turn {
            pass: soonest.filter(is_due),
            until,
        }
    }
}

/// what the threads found, up to some pass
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
            let is_here = |part: &u32| home[*part as usize].0 == thread;
            let parts: Vec<u32> = by_place.iter().copied().filter(is_here).collect();
            // those of this thread, and then those of others that they send to
            let (mut known, mut places) = (parts.clone(), BTreeMap::new());
            let mut place = |part: u32| match home[part as usize] {
                (at, place) if at == thread => place,
                _ => *places.entry(part).or_insert_with(|| {
                    known.push(part);
                    known.len() as u32 - 1
                }),
            };
            for part in &parts {
                let (at, this) = (*part as usize, sealed.parts[*part as usize]);
                let node = this.node.0 as usize;
                let (place, own) = *own[node].get_or_insert_with(|| {
                    here.extend(nodes[node].take());
                    (
                        here.len() as u32 - 1,
                        edges.node(sealed.edges(this.node), &mut place),
                    )
                });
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
            let order = known.iter().map(|part| visits[*part as usize]);
            let calendar = Calendar::new((step, last), phases, order.collect());
            let ahead: Vec<u64> = known.iter().map(|part| ahead[*part as usize]).collect();
            let cells = Cells::new(parts.len() as u32, calendar, &ahead);
            let away = known[parts.len()..].iter();
            Crew {
                nodes: here,
                checksums: checksum.then(|| Checksums::new(seats.len())),
                seats,
                away: away.map(|part| home[*part as usize]).collect(),
                out: Outbox::new(edges, cells, None),
                seed: sealed.seed,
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
            begun: 0,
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
    /// use margay::model::open_loop::{Config, OpenLoop};
    /// use margay::model::{Flow, Input, Network, Queue, cable};
    ///
    /// let mut network = Network::new(1);
    /// let switch = network.switch(Duration::from_ns(250));
    /// let queues = [Queue::new(1 << 24)];
    /// let hosts = [(); 3].map(|()| {
    ///     let nic = OpenLoop::new(Config { mss: 4_096, header: 64, class: 0, spray: false });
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
        let parts = meant(parts, node, self.node(node).part(&input))?;
        if self.events() > 0 && time <= self.now() {
            return Err(InputError::Past(time));
        }
        let time = instant(time)?;
        for part in parts {
            let (thread, place) = self.home[part];
            if self.crews[thread as usize].out.cells.is_early(place, time) {
                self.rearrange(time);
            }
            let crew = &mut self.crews[thread as usize];
            crew.seats[place as usize].expect(time, input.clone());
            crew.out.cells.expect(place, time);
        }
        self.begun = self.begun.min(time);
        Ok(())
    }

    /// the passes of all threads begin with that of `first` again
    fn rearrange(&mut self, first: u64) {
        for crew in &mut self.crews {
            crew.out.cells.rearrange(first, &mut crew.out.edges);
        }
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

    /// parts of a pass. threads meet at the beginning of each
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
        let until = until.as_ps().min(END - 1);
        if until < self.begun {
            return Ok(());
        }
        let begun = std::mem::replace(&mut self.begun, until + 1);
        let mut soonest = None;
        for crew in &mut self.crews {
            let out = &mut crew.out;
            out.recording = sink.keeps();
            let pass = out.cells.go_on(begun);
            soonest = soonest.into_iter().chain(pass).min();
        }
        let turn = Turn::new(soonest, until, self.crews[0].out.cells.calendar.bounds);
        if turn.pass.is_none() {
            return Ok(());
        }
        let mut report = Report::new();
        match &mut self.crews[..] {
            [crew] => crew.alone(turn, self.phases, &mut report, sink),
            crews => together(crews, turn, self.phases, &mut report, sink),
        }
        let mut first = None;
        for crew in &mut self.crews {
            report.records.append(&mut crew.out.records);
            let least = crew.out.cells.stop(&mut crew.out.bodies);
            first = first.into_iter().chain(least).min();
        }
        if let Some(first) = first {
            self.rearrange(first);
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
            away: crew.away.clone(),
            out: crew.out.copy(),
            checksums: crew.checksums.clone(),
            seed: crew.seed,
            order: InOrder::default(),
            broken: crew.broken,
        };
        Parallel {
            crews: self.crews.iter().map(crew).collect(),
            home: self.home.clone(),
            first: self.first.clone(),
            phases: self.phases,
            step: self.step,
            begun: self.begun,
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
        while let Some(pass) = turn.pass {
            self.out.cells.turn(pass);
            for phase in 0..phases as u32 {
                self.visit_all(phase, turn.until);
            }
            self.report(pass + 1, report);
            turn = turn.next(self.out.cells.calendar.bounds, report);
            report.write(sink);
        }
    }

    /// one of several threads. they meet at the beginning of each phase. `ready`: called when
    /// all have done a pass
    fn beside(
        &mut self,
        thread: usize,
        phases: usize,
        shared: &Shared<N>,
        mut ready: impl FnMut(&mut Report<N>),
    ) {
        let _lost = Lost(&shared.barrier);
        let bounds = self.out.cells.calendar.bounds;
        let (mut pass, mut round) = (shared.turn().pass.unwrap_or(0), 0);
        let mut mail: Vec<_> = (0..shared.threads).map(|_| Mail::default()).collect();
        loop {
            self.out.cells.turn(pass);
            self.report(pass, &mut lock(&shared.report));
            self.post((round, 0), thread, shared, &mut mail);
            if !shared.barrier.wait(|| shared.decide(bounds)) {
                return;
            }
            if thread == 0 {
                ready(&mut lock(&shared.ready));
            }
            self.collect(round, thread, shared);
            round += 1;
            let turn = shared.turn();
            match turn.pass {
                Some(next) if next == pass => (),
                // nothing is due before, and nobody has posted anything
                Some(next) => {
                    pass = next;
                    continue;
                }
                // what was posted is for a later run
                None => return,
            }
            self.visit_all(0, turn.until);
            for phase in 1..phases as u32 {
                self.post((round, phase), thread, shared, &mut mail);
                if !shared.barrier.wait(|| ()) {
                    return;
                }
                self.collect(round, thread, shared);
                round += 1;
                self.visit_all(phase, turn.until);
            }
            pass += 1;
        }
    }

    /// hands over what other threads need for this phase. `mail`: empty, one for each of them
    fn post(
        &mut self,
        (round, phase): (usize, u32),
        thread: usize,
        shared: &Shared<N>,
        mail: &mut [MailOf<N>],
    ) {
        let mut from = 0;
        let Outbox { cells, bodies, .. } = &mut self.out;
        while let Some(place) = cells.away(phase, from) {
            from = place + 1;
            let (to, there) = self.away[place as usize - self.seats.len()];
            cells.hand_over((place, there), &mut mail[to as usize], bodies);
        }
        for (to, mail) in mail.iter_mut().enumerate() {
            // what is there has been read, and leaves its memory
            std::mem::swap(mail, &mut lock(shared.mail(round, (thread, to))));
        }
    }

    /// takes in what other threads have posted for this one
    fn collect(&mut self, round: usize, thread: usize, shared: &Shared<N>) {
        let Outbox { cells, bodies, .. } = &mut self.out;
        for from in 0..shared.threads {
            cells.take_over(&mut lock(shared.mail(round, (from, thread))), bodies);
        }
    }

    fn visit_all(&mut self, phase: u32, until: u64) {
        let mut from = 0;
        while let Some(place) = self.out.cells.calendar.visit(phase, from) {
            from = place + 1;
            self.visit(place, until);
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
            seed,
            order,
            broken,
            ..
        } = self;
        let at = place as usize;
        let seat = &mut seats[at];
        let Some(visit) = out.cells.open(place, until, &mut out.bodies) else {
            return;
        };
        let Visit {
            times: (from, limit),
            base,
            mut items,
        } = visit;
        let given = (base, &mut items, seat.fan_in);
        let (part, times, inputs) = (seat.at.part.number, (from, limit), &mut seat.inputs);
        let order = (Ties::new(*seed, seat.at.part.node, seat.fan_in), order);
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

    /// adds what this thread found in the passes before `pass`, and the first that it has
    /// something to do in from there on
    fn report(&mut self, pass: u64, report: &mut Report<N>) {
        let cells = &self.out.cells;
        let soonest = cells.soonest(pass);
        report.soonest = report.soonest.into_iter().chain(soonest).min();
        report.broken = first(report.broken, self.broken);
        let bounds = cells.calendar.bounds;
        if let Some(covered) = pass.checked_sub(1).and_then(|last| bounds.covered(last)) {
            let passed = |entry: &mut Entry<N::Record>| entry.0 <= covered;
            (report.records).extend(self.out.records.extract_if(.., passed));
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

type MailOf<N> = Mail<<N as Node>::Message, <N as Node>::Body>;

struct Shared<N: Node> {
    threads: usize,
    barrier: Barrier,
    /// for rounds with an even number and the others: a thread may post for the next while
    /// another collects
    mail: [Vec<Mutex<MailOf<N>>>; 2],
    /// `Turn`, with `u64::MAX` for none
    pass: AtomicU64,
    until: AtomicU64,
    /// of the passes done by all, and by some
    ready: Mutex<Report<N>>,
    report: Mutex<Report<N>>,
}

impl<N: Node> Shared<N> {
    fn mail(&self, round: usize, (from, to): (usize, usize)) -> &Mutex<MailOf<N>> {
        &self.mail[round % 2][to * self.threads + from]
    }

    fn turn(&self) -> Turn {
        let pass = self.pass.load(Ordering::Relaxed);
        Turn {
            pass: (pass < u64::MAX).then_some(pass),
            until: self.until.load(Ordering::Relaxed),
        }
    }

    /// every thread has reported and waits
    fn decide(&self, bounds: Bounds) {
        let report = &mut *lock(&self.report);
        let turn = self.turn().next(bounds, report);
        (self.pass).store(turn.pass.unwrap_or(u64::MAX), Ordering::Relaxed);
        self.until.store(turn.until, Ordering::Relaxed);
        let mut ready = lock(&self.ready);
        ready.broken = report.broken;
        ready.records.append(&mut report.records);
    }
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
    let mail = |_| Mutex::new(Mail::default());
    let shared = Shared {
        threads,
        barrier: Barrier::new(threads),
        mail: std::array::from_fn(|_| (0..threads * threads).map(mail).collect()),
        pass: AtomicU64::new(turn.pass.unwrap_or(u64::MAX)),
        until: AtomicU64::new(turn.until),
        ready: Mutex::new(Report::new()),
        report: Mutex::new(Report::new()),
    };
    thread::scope(|scope| {
        let (first, others) = crews.split_first_mut().expect("two crews or more");
        for (thread, crew) in (1..).zip(others) {
            let shared = &shared;
            scope.spawn(move || crew.beside(thread, phases, shared, |_| ()));
        }
        first.beside(0, phases, &shared, |ready| ready.write(sink));
    });
    let ready = shared.ready.into_inner();
    *report = ready.unwrap_or_else(PoisonError::into_inner);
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

    /// returns once every thread has called it. the last runs `meanwhile` before any goes on.
    /// false if one will not come
    fn wait(&self, meanwhile: impl FnOnce()) -> bool {
        let round = self.round.load(Ordering::Acquire);
        if self.here.fetch_add(1, Ordering::AcqRel) + 1 == self.threads {
            meanwhile();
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
