//! round robin: classes of a port that send by turns

use super::port::{Queue, RoundRobin};

#[derive(Clone)]
pub(super) struct Turns {
    first: usize,
    /// `first` and the classes after it: what each sends in a turn, and its deficit, in bytes
    /// or in packets
    classes: Box<[(RoundRobin, u32)]>,
    /// whose turn it is, counted from `first`
    turn: usize,
}

impl RoundRobin {
    /// what a turn adds to the deficit
    fn quantum(self) -> u32 {
        match self {
            RoundRobin::Packet => 1,
            RoundRobin::Deficit(bytes) => bytes,
        }
    }

    /// what a packet takes from it
    fn cost(self, bytes: u32) -> u32 {
        match self {
            RoundRobin::Packet => 1,
            RoundRobin::Deficit(_) => bytes,
        }
    }
}

impl Turns {
    /// `None` if no class takes turns
    pub(super) fn new(queues: &[Queue]) -> Option<Turns> {
        let first = (queues.iter()).position(|queue| queue.round_robin.is_some())?;
        let turns = queues[first..].iter().map_while(|queue| queue.round_robin);
        let mut classes: Box<[_]> = turns.map(|turn| (turn, 0)).collect();
        let mut rest = queues[first + classes.len()..].iter();
        assert!(
            rest.all(|queue| queue.round_robin.is_none()),
            "classes that take turns are next to each other"
        );
        assert!(
            classes.iter().all(|(turn, _)| turn.quantum() > 0),
            "a class with a quantum of 0 never sends"
        );
        classes[0].1 = classes[0].0.quantum();
        Some(Turns {
            first,
            classes,
            turn: 0,
        })
    }

    /// the class that sends, where `class` is the first that can. `next`: bytes of the packet
    /// that a class sends next, or `None` if it cannot send now
    pub(super) fn pick(&mut self, class: usize, next: impl Fn(usize) -> Option<u32>) -> usize {
        if !(self.first..self.first + self.classes.len()).contains(&class) {
            return class;
        }
        loop {
            let class = self.first + self.turn;
            let (turn, deficit) = &mut self.classes[self.turn];
            match next(class).map(|bytes| turn.cost(bytes)) {
                Some(cost) if cost <= *deficit => {
                    *deficit -= cost;
                    return class;
                }
                Some(_) => {}
                // a class without packets saves nothing
                None => *deficit = 0,
            }
            self.turn = (self.turn + 1) % self.classes.len();
            let (turn, deficit) = &mut self.classes[self.turn];
            *deficit = deficit.saturating_add(turn.quantum());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Random;

    /// no turns for a class with a quantum of 0
    fn turns(quanta: &[u32]) -> Turns {
        let queue = |quantum: &u32| Queue {
            round_robin: (*quantum > 0).then_some(RoundRobin::Deficit(*quantum)),
            ..Queue::new(1)
        };
        let queues: Vec<Queue> = quanta.iter().map(queue).collect();
        Turns::new(&queues).expect("some have a quantum")
    }

    /// the bound of the paper: while both have packets, what two classes have sent in units of
    /// their quanta differs by one turn and a packet of each
    #[test]
    fn classes_send_by_their_quanta_whatever_their_packets() {
        const MAX: u32 = 9_000;
        let quanta = [0, 20_000, 1_000, 5_000];
        let (mut turns, mut dice) = (turns(&quanta), Random::new(1, 0, 0));
        let mut size = || 64 + dice.below(u64::from(MAX) - 63) as u32;
        let mut next = [(); 4].map(|()| size());
        let mut sent = [0u64; 4];
        for _ in 0..10_000 {
            let class = turns.pick(1, |class| Some(next[class]));
            sent[class] += u64::from(next[class]);
            next[class] = size();
            for (a, b) in [(1, 2), (1, 3), (2, 3)] {
                let of = |class: usize| sent[class] as f64 / f64::from(quanta[class]);
                let packet = |class: usize| f64::from(MAX) / f64::from(quanta[class]);
                let apart = (of(a) - of(b)).abs();
                assert!(apart <= 1.0 + packet(a) + packet(b), "{a} and {b}: {apart}");
            }
        }
    }

    #[test]
    fn a_class_that_cannot_send_saves_nothing() {
        let mut turns = turns(&[1_000, 1_000]);
        for _ in 0..50 {
            assert_eq!(turns.pick(1, |class| (class == 1).then_some(1_000)), 1);
        }
        let both = [(); 6].map(|()| turns.pick(0, |_| Some(1_000)));
        assert_eq!(both, [0, 1, 0, 1, 0, 1]);
    }

    /// whatever its size, and beside a class that counts bytes
    #[test]
    fn a_class_can_send_a_packet_a_turn() {
        let queue = |round_robin| Queue {
            round_robin: Some(round_robin),
            ..Queue::new(1)
        };
        let queues = [
            queue(RoundRobin::Packet),
            queue(RoundRobin::Packet),
            queue(RoundRobin::Deficit(2_000)),
        ];
        let mut turns = Turns::new(&queues).expect("all take turns");
        let sizes = [60, 9_000, 1_000];
        let sent = [(); 8].map(|()| turns.pick(0, |class| Some(sizes[class])));
        assert_eq!(sent, [0, 1, 2, 2, 0, 1, 2, 2]);
    }

    #[test]
    #[should_panic = "next to each other"]
    fn classes_that_take_turns_are_neighbours() {
        turns(&[1_000, 0, 1_000]);
    }
}
