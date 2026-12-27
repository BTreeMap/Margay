//! deficit round robin (Shreedhar and Varghese, SIGCOMM 1995): classes of a port that send by
//! turns, each as many bytes a turn as its quantum on average

use super::port::Queue;

#[derive(Clone)]
pub(super) struct Turns {
    first: usize,
    /// quantum and deficit of `first` and of the classes after it
    classes: Box<[(u32, u32)]>,
    /// whose turn it is, counted from `first`
    turn: usize,
}

impl Turns {
    /// `None` if no class has a quantum
    pub(super) fn new(queues: &[Queue]) -> Option<Turns> {
        let first = (queues.iter()).position(|queue| queue.quantum.is_some())?;
        let quanta = queues[first..].iter().map_while(|queue| queue.quantum);
        let mut classes: Box<[_]> = quanta.map(|quantum| (quantum.get(), 0)).collect();
        let mut rest = queues[first + classes.len()..].iter();
        assert!(
            rest.all(|queue| queue.quantum.is_none()),
            "classes with a quantum are next to each other"
        );
        classes[0].1 = classes[0].0;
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
            let (_, deficit) = &mut self.classes[self.turn];
            match next(class) {
                Some(bytes) if bytes <= *deficit => {
                    *deficit -= bytes;
                    return class;
                }
                Some(_) => {}
                // a class without packets saves nothing
                None => *deficit = 0,
            }
            self.turn = (self.turn + 1) % self.classes.len();
            let (quantum, deficit) = &mut self.classes[self.turn];
            *deficit = deficit.saturating_add(*quantum);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Random;
    use std::num::NonZeroU32;

    fn turns(quanta: &[u32]) -> Turns {
        let queue = |quantum: &u32| Queue {
            quantum: NonZeroU32::new(*quantum),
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

    #[test]
    #[should_panic = "next to each other"]
    fn classes_that_take_turns_are_neighbours() {
        turns(&[1_000, 0, 1_000]);
    }
}
