//! the highest value of late, after Kathleen Nichols' filter in Linux: of three samples the
//! best is kept, and the next in line once it is too old

/// each sample later and lower than the one before, by the time it came at
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) struct Highest([(u64, u64); 3]);

impl Highest {
    pub const NONE: Highest = Highest([(0, 0); 3]);

    pub fn highest(&self) -> u64 {
        self.0[0].1
    }

    /// `value` came at `now`. what is more than `window` old goes
    pub fn update(&mut self, now: u64, value: u64, window: u64) {
        let (new, best) = ((now, value), &mut self.0);
        if value >= best[0].1 || now - best[2].0 > window {
            *best = [new; 3];
            return;
        }
        if value >= best[1].1 {
            (best[1], best[2]) = (new, new);
        } else if value >= best[2].1 {
            best[2] = new;
        }
        let age = now - best[0].0;
        if age > window {
            *best = [best[1], best[2], new];
            if now - best[0].0 > window {
                *best = [best[1], best[2], new];
            }
        } else if best[1].0 == best[0].0 && age > window / 4 {
            (best[1], best[2]) = (new, new);
        } else if best[2].0 == best[1].0 && age > window / 2 {
            best[2] = new;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// against all values of the window. the filter may forget one that came between its
    /// samples, and so be below the highest, but never below the latest, nor above all
    #[test]
    fn the_highest_of_the_window_is_kept() {
        let mut random = crate::model::Random::new(7, 0, 0);
        let (mut filter, mut values) = (Highest::NONE, Vec::new());
        let mut exact = 0;
        for now in 0..10_000 {
            let value = random.below(1_000);
            values.push(value);
            filter.update(now, value, 10);
            let window = &values[values.len().saturating_sub(11)..];
            let highest = *window.iter().max().unwrap();
            assert!((value..=highest).contains(&filter.highest()));
            exact += u64::from(filter.highest() == highest);
        }
        assert!(exact > 9_000, "{exact}");
    }
}
