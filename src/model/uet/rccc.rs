//! RCCC, receiver-credit congestion control (UE 1.1, 3.6.14), which follows EQDS (Olteanu
//! et al., NSDI 2022). a receiver gives out credit at the speed of its links, in turns to
//! all that want to send to it, and a sender spends what it was given. counts on the wire
//! are totals in units of 256 bytes that wrap: a later one makes up for one that is lost.
//! not written: a credit rate that changes (3.6.14.7)

use super::since;
use crate::kernel::Duration;
use crate::model::directory::HostId;
use crate::model::packet::Address;
use std::collections::{BTreeMap, VecDeque};

/// bytes that a count on the wire stands for
const UNIT: u32 = 256;

/// `presets::ue_1_1::rccc` gives the standard's defaults for a network
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Config {
    /// nominal size of a full packet, in bytes
    pub mtu: u32,
    /// MaxWnd, in bytes: what a sender starts with before any was given, the most it asks
    /// for ahead, and the most it is given while it asks for none
    pub max_wnd: u32,
    /// bytes that one Credit CP gives, a multiple of 256
    pub grant: u32,
    /// from a Credit CP that gives `grant` to the next. one that gives less takes less
    pub interval: Duration,
    /// a sender with something for `n` receivers asks each for an `n`th of what it could
    /// use, so that less credit is given to it than it has time to spend
    pub share: bool,
}

/// Table 3-100: the credit of a PDC at its sender
#[derive(Clone, Debug)]
pub(super) struct Credit {
    /// bytes left. below zero by less than the last packet
    left: i64,
    /// cumulative_credit
    given: u32,
    /// credit_target, as the receiver was last told
    target: u32,
    /// `left` was not given: the receiver has not answered yet
    speculating: bool,
}

impl Credit {
    pub fn new(config: &Config) -> Credit {
        Credit {
            left: config.max_wnd.into(),
            given: 0,
            target: 0,
            speculating: true,
        }
    }

    pub fn has_some(&self) -> bool {
        self.left > 0
    }

    pub fn spend(&mut self, bytes: u64) {
        self.left -= bytes as i64;
    }

    /// what was not given ends with the first answer
    pub fn answered(&mut self) {
        if std::mem::replace(&mut self.speculating, false) {
            self.left = self.left.min(0);
        }
    }

    pub fn receive(&mut self, given: u32) {
        self.answered();
        if let Some(more) = since(given, self.given) {
            self.left += i64::from(more) * i64::from(UNIT);
            self.given = given;
        }
    }

    /// computeCreditTarget, for a header that tells the receiver. `backlog`: bytes to send.
    /// `busy`: receivers its host has something for
    pub fn tell(&mut self, config: &Config, backlog: u64, busy: usize) -> u32 {
        let mut more = backlog.min(config.max_wnd.into()) as i64 - self.left;
        if self.speculating || more > 0 {
            more = more.max(config.mtu.into());
        }
        if config.share {
            more /= busy as i64;
        }
        let more = more.div_euclid(UNIT.into());
        self.target = self.given.wrapping_add_signed(more as i32);
        self.target
    }

    /// what to ask for in a packet of its own: more than the receiver was told
    pub fn ask(&mut self, config: &Config, backlog: u64, busy: usize) -> Option<u32> {
        let told = self.target;
        let target = self.tell(config, backlog, busy);
        since(target, told)
            .is_some_and(|more| more > 0)
            .then_some(target)
    }
}

/// Tables 3-101 and 3-102: the credit a receiver gives out
#[derive(Clone, Debug, Default)]
pub(super) struct Pacer {
    accounts: BTreeMap<HostId, Account>,
    /// senders that want more than they were given, in the order of their turns
    active: VecDeque<HostId>,
    /// senders that want none. some of `active` may still be here
    idle: VecDeque<HostId>,
}

#[derive(Clone, Debug)]
struct Account {
    /// credit_target, the highest
    target: u32,
    /// cumulative_credit
    given: u32,
    /// how its last packet came: port, address and entropy value
    back: (u32, Address, u32),
    /// it is in `Pacer::active`, and in `Pacer::idle`
    active: bool,
    idle: bool,
}

/// one Credit CP
pub(super) struct Grant {
    pub to: HostId,
    pub back: (u32, Address, u32),
    /// all that was given to the sender so far
    pub given: u32,
    /// until the next
    pub pause: Duration,
}

impl Pacer {
    /// `src` wants credit up to `target`. what it was given, if that is no news
    pub fn want(&mut self, src: HostId, target: u32, back: (u32, Address, u32)) -> Option<u32> {
        let account = self.accounts.entry(src).or_insert(Account {
            target: 0,
            given: 0,
            back,
            active: false,
            idle: false,
        });
        account.back = back;
        if since(target, account.target).unwrap_or(0) == 0 {
            return Some(account.given);
        }
        account.target = target;
        if !account.active && since(target, account.given).unwrap_or(0) > 0 {
            account.active = true;
            self.active.push_back(src);
        }
        None
    }

    /// to the sender whose turn it is. if none wants credit an idle one is given some, so
    /// that it can start at once
    pub fn grant(&mut self, config: &Config) -> Option<Grant> {
        let full = config.grant / UNIT;
        let wants = self.active.pop_front();
        let to = wants.or_else(|| self.idle.pop_front())?;
        let account = self.accounts.get_mut(&to).expect("made by `want`");
        let mut more = full;
        if wants.is_some() {
            let wanted = since(account.target, account.given).expect("else it is not active");
            more = wanted.min(full);
            account.active = wanted > full;
            if account.active {
                self.active.push_back(to);
            } else if !std::mem::replace(&mut account.idle, true) {
                self.idle.push_back(to);
            }
        }
        account.given = account.given.wrapping_add(more);
        if wants.is_none() {
            let ahead = since(account.given, account.target).unwrap_or(0);
            account.idle = ahead < config.max_wnd / UNIT;
            if account.idle {
                self.idle.push_back(to);
            }
        }
        Some(Grant {
            to,
            back: account.back,
            given: account.given,
            pause: Duration::from_ps(config.interval.as_ps() * u64::from(more) / u64::from(full)),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::SwitchId;

    const CONFIG: Config = Config {
        mtu: 4_096,
        max_wnd: 32_768,
        grant: 16_384,
        interval: Duration::from_us(1),
        share: false,
    };
    const BACK: (u32, Address, u32) = (0, Address::new(SwitchId(0), 0), 0);

    /// who, all it was given, and nanoseconds until the next
    fn grants(pacer: &mut Pacer, count: usize) -> Vec<(u32, u32, u64)> {
        let grants = (0..count).map_while(|_| pacer.grant(&CONFIG));
        let row = |grant: Grant| (grant.to.0, grant.given, grant.pause.as_ps() / 1_000);
        grants.map(row).collect()
    }

    /// 64 units a turn. a sender that wants less gets less, and the next comes sooner. then
    /// each idle one gets 32,768 bytes, 128 units, more than it asked for
    #[test]
    fn credit_goes_round() {
        let mut pacer = Pacer::default();
        for (sender, target) in [(1, 16), (2, 64), (3, 144)] {
            assert_eq!(pacer.want(HostId(sender), target, BACK), None);
        }
        assert_eq!(pacer.want(HostId(2), 64, BACK), Some(0));
        assert_eq!(
            grants(&mut pacer, 5),
            [
                (1, 16, 250),
                (2, 64, 1_000),
                (3, 64, 1_000),
                (3, 128, 1_000),
                (3, 144, 250)
            ]
        );
        assert_eq!(
            grants(&mut pacer, 3),
            [(1, 80, 1_000), (2, 128, 1_000), (3, 208, 1_000)]
        );
        // it was given 80 already
        pacer.want(HostId(1), 80, BACK);
        assert_eq!(
            grants(&mut pacer, 9),
            [
                (1, 144, 1_000),
                (2, 192, 1_000),
                (3, 272, 1_000),
                (1, 208, 1_000)
            ]
        );
        pacer.want(HostId(2), 200, BACK);
        assert_eq!(grants(&mut pacer, 1), [(2, 200, 125)]);
    }

    /// a sender spends its first window, and what is left of it goes with the first answer
    #[test]
    fn a_sender_asks_for_what_it_spends() {
        let mut credit = Credit::new(&CONFIG);
        let backlog = 1 << 20;
        for sent in 1..=3 {
            credit.spend(4_096);
            assert_eq!(credit.tell(&CONFIG, backlog, 1), 16 * sent);
        }
        assert!(credit.has_some());
        credit.receive(16);
        assert_eq!(credit.left, 4_096);
        // the window ahead of what it was given
        assert_eq!(credit.tell(&CONFIG, backlog, 1), 16 + 112);
        // an older one, that was overtaken
        credit.receive(8);
        assert_eq!(credit.left, 4_096);
        assert_eq!(credit.ask(&CONFIG, backlog, 1), None);
        // the last bytes are asked for as a full packet
        credit.spend(4_096);
        assert_eq!(credit.tell(&CONFIG, 100, 1), 16 + 16);
        assert_eq!(credit.tell(&CONFIG, 0, 1), 16);
    }

    #[test]
    fn counts_wrap() {
        let mut credit = Credit::new(&CONFIG);
        credit.answered();
        credit.given = u32::MAX - 7;
        assert_eq!(credit.tell(&CONFIG, 1 << 20, 1), 120);
        credit.receive(8);
        assert_eq!(credit.left, 16 * 256);
        let mut pacer = Pacer::default();
        pacer.want(HostId(1), 1, BACK);
        pacer.accounts.get_mut(&HostId(1)).unwrap().given = u32::MAX - 7;
        assert_eq!(grants(&mut pacer, 1), [(1, 1, 140)]);
    }
}
