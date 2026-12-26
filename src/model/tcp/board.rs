//! what a sender with SACK (RFC 2018) knows of its segments: which have arrived, which are
//! lost as RACK has it (RFC 8985), which goes next, and how fast the path delivers
//! (draft-ietf-ccwg-bbr, section 4.1)

use super::congestion::{LostSegment, RateSample};
use crate::kernel::{Duration, Time};
use crate::model::Rate;
use std::collections::VecDeque;
use std::ops::Range;

/// a segment goes by its number: `n` starts at byte `n * mss`
#[derive(Clone)]
pub(super) struct Board {
    mss: u64,
    /// of the flow, in bytes
    size: u64,
    /// `snd_una`
    una: u64,
    /// `una` and all that left after it
    segments: VecDeque<Sent>,
    /// everything before it has arrived, is lost, or left more than once
    oldest: u64,
    /// what left again, and when. void once it has arrived or left again since
    again: VecDeque<(Time, u64)>,
    /// to be sent again, in the order found. void once it has arrived
    lost: VecDeque<u64>,
    /// bytes sent, and neither arrived nor lost, and all that were ever taken for lost
    in_flight: u64,
    lost_bytes: u64,
    /// segments that have arrived after one that has not
    sacked: u32,
    /// bytes that have arrived, and when the last of them did
    delivered: u64,
    delivered_at: Time,
    /// when the segment left that the last rate sample was for
    first_sent: Time,
    /// until `delivered` has reached this, samples say less than the path could do
    app_limited_until: u64,
    min_rtt: Duration,
    /// of what has arrived, the segment that left last, and its RTT
    rack: (Time, u64),
    rack_rtt: Duration,
    /// one past the highest number that has arrived
    fack: u64,
    /// a segment that left once has arrived after a later one
    reordered: bool,
}

#[derive(Clone, Copy)]
struct Sent {
    at: Time,
    fate: Fate,
    /// it left more than once
    again: bool,
    app_limited: bool,
    /// what the board had when it left. it counts in `in_flight` itself
    delivered: u64,
    delivered_at: Time,
    first_sent: Time,
    in_flight: u64,
    lost_bytes: u64,
    /// once it has arrived, a later number up to which all have
    skip: u64,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Fate {
    InFlight,
    Lost,
    Arrived,
}

/// what one ACK says for the first time
#[derive(Clone, Copy, Default)]
pub(super) struct News {
    /// bytes
    pub delivered: u64,
    pub sample: Option<RateSample>,
}

impl Board {
    pub fn new(mss: u64, size: u64, now: Time) -> Board {
        Board {
            mss,
            size,
            una: 0,
            segments: VecDeque::new(),
            oldest: 0,
            again: VecDeque::new(),
            lost: VecDeque::new(),
            in_flight: 0,
            lost_bytes: 0,
            sacked: 0,
            delivered: 0,
            delivered_at: now,
            first_sent: now,
            app_limited_until: 0,
            min_rtt: Duration::MAX,
            rack: (Time::ZERO, 0),
            rack_rtt: Duration::ZERO,
            fack: 0,
            reordered: false,
        }
    }

    pub fn in_flight(&self) -> u64 {
        self.in_flight
    }

    pub fn delivered(&self) -> u64 {
        self.delivered
    }

    /// something has arrived after a segment that has not
    pub fn has_gap(&self) -> bool {
        self.sacked > 0
    }

    /// number after the last one sent
    fn end(&self) -> u64 {
        self.una + self.segments.len() as u64
    }

    fn sent(&mut self, number: u64) -> &mut Sent {
        &mut self.segments[(number - self.una) as usize]
    }

    fn bytes(&self, number: u64) -> u64 {
        self.mss.min(self.size - number * self.mss)
    }

    /// the segment to send next, by its first byte: the first of the lost, else a new one
    pub fn next(&mut self) -> Option<u64> {
        while let Some(&number) = self.lost.front() {
            if number >= self.una && self.sent(number).fate == Fate::Lost {
                return Some(number * self.mss);
            }
            self.lost.pop_front();
        }
        let new = self.end() * self.mss;
        (new < self.size).then_some(new)
    }

    /// the last one sent, by its first byte
    pub fn last(&self) -> u64 {
        (self.end() - 1) * self.mss
    }

    /// the segment at `seq` leaves. returns whether it left before
    pub fn leaves(&mut self, seq: u64, now: Time) -> bool {
        let (number, bytes) = (seq / self.mss, self.bytes(seq / self.mss));
        if self.segments.is_empty() {
            (self.first_sent, self.delivered_at) = (now, now);
        }
        let again = number < self.end();
        // the probe of RFC 8985 may send one that is still in flight
        if again && self.sent(number).fate == Fate::InFlight {
            self.in_flight -= bytes;
        }
        self.in_flight += bytes;
        let sent = Sent {
            at: now,
            fate: Fate::InFlight,
            again,
            app_limited: self.delivered < self.app_limited_until,
            delivered: self.delivered,
            delivered_at: self.delivered_at,
            first_sent: self.first_sent,
            in_flight: self.in_flight,
            lost_bytes: self.lost_bytes,
            skip: number + 1,
        };
        if again {
            *self.sent(number) = sent;
            self.again.push_back((now, number));
        } else {
            self.segments.push_back(sent);
        }
        again
    }

    /// what is in flight now will say nothing of what the path could do
    pub fn mark_app_limited(&mut self) {
        self.app_limited_until = self.delivered + self.in_flight.max(1);
    }

    /// an ACK up to byte `ack` and for the bytes of `sack`, brought about by a segment that
    /// left at `ts`
    pub fn acknowledge(&mut self, now: Time, ack: u64, sack: Range<u64>, ts: Time) -> News {
        let (before, mut newest) = (self.delivered, None);
        let until = ack.div_ceil(self.mss);
        while self.una < until {
            if self.sent(self.una).fate == Fate::Arrived {
                self.sacked -= 1;
            } else {
                self.arrives(self.una, now, ts, &mut newest);
            }
            self.segments.pop_front();
            self.una += 1;
        }
        let end = sack.end.div_ceil(self.mss).min(self.end());
        let mut number = self.not_arrived(sack.start / self.mss);
        while number < end {
            self.arrives(number, now, ts, &mut newest);
            self.sacked += 1;
            number = self.not_arrived(number);
        }
        News {
            delivered: self.delivered - before,
            sample: newest.and_then(|(_, sent)| self.sample(sent, now)),
        }
    }

    /// the first from `number` on that is not known to have arrived
    fn not_arrived(&mut self, number: u64) -> u64 {
        let number = number.max(self.una);
        let mut at = number;
        while at < self.end() && self.sent(at).fate == Fate::Arrived {
            at = self.sent(at).skip;
        }
        if at > number {
            self.sent(number).skip = at;
        }
        at
    }

    fn arrives(&mut self, number: u64, now: Time, ts: Time, newest: &mut Option<(u64, Sent)>) {
        let bytes = self.bytes(number);
        let sent = *self.sent(number);
        if sent.fate == Fate::InFlight {
            self.in_flight -= bytes;
        }
        self.sent(number).fate = Fate::Arrived;
        self.delivered += bytes;
        self.delivered_at = now;
        if newest.is_none_or(|(last, known)| (sent.at, number) > (known.at, last)) {
            *newest = Some((number, sent));
            self.first_sent = sent.at;
        }
        // an ACK soon after it left again is for the time before
        let rtt = now - sent.at;
        if !sent.again || ts >= sent.at && rtt >= self.min_rtt {
            self.min_rtt = self.min_rtt.min(rtt);
            if (sent.at, number) >= self.rack {
                (self.rack, self.rack_rtt) = ((sent.at, number), rtt);
            }
        }
        if number >= self.fack {
            self.fack = number + 1;
        } else if !sent.again {
            self.reordered = true;
        }
    }

    /// the rate of delivery from when `sent` left to `now`. a sample over less than an RTT is none
    fn sample(&self, sent: Sent, now: Time) -> Option<RateSample> {
        let interval = (sent.at - sent.first_sent).max(now - sent.delivered_at);
        let delivered = self.delivered - sent.delivered;
        (interval >= self.min_rtt && interval > Duration::ZERO).then(|| RateSample {
            rate: Rate::per(delivered, interval),
            prior_delivered: sent.delivered,
            delivered,
            in_flight: sent.in_flight,
            lost: self.lost_bytes - sent.lost_bytes,
            app_limited: sent.app_limited,
        })
    }

    /// how much later than the others a segment may arrive and not be taken for lost
    pub fn reordering_window(&self, recovering: bool, srtt: Duration) -> Duration {
        if !self.reordered && (recovering || self.sacked >= 3) {
            Duration::ZERO
        } else {
            Duration::from_ps(self.min_rtt.as_ps() / 4).min(srtt)
        }
    }

    /// takes for lost what left before a segment that has arrived, by more than `window`,
    /// and calls `tell` for each. returns how many bytes, and when the next segment is due
    pub fn detect(
        &mut self,
        now: Time,
        window: Duration,
        mut tell: impl FnMut(&LostSegment),
    ) -> (u64, Option<Time>) {
        let limit = |board: &Board, at: Time| at + board.rack_rtt + window;
        let (mut lost, mut due) = (0, None);
        self.oldest = self.oldest.max(self.una);
        while self.oldest < self.end() {
            let (number, sent) = (self.oldest, *self.sent(self.oldest));
            if sent.fate == Fate::InFlight && !sent.again {
                if (sent.at, number) >= self.rack {
                    break;
                }
                if limit(self, sent.at) > now {
                    due = Some(limit(self, sent.at));
                    break;
                }
                lost += self.lose(number, now, &mut tell);
            }
            self.oldest += 1;
        }
        while let Some(&(at, number)) = self.again.front() {
            if self.is_in_flight_since(number, at) {
                if (at, number) >= self.rack {
                    break;
                }
                if limit(self, at) > now {
                    let next = limit(self, at);
                    due = Some(due.map_or(next, |due: Time| due.min(next)));
                    break;
                }
                lost += self.lose(number, now, &mut tell);
            }
            self.again.pop_front();
        }
        (lost, due)
    }

    fn is_in_flight_since(&mut self, number: u64, at: Time) -> bool {
        number >= self.una && {
            let sent = self.sent(number);
            sent.fate == Fate::InFlight && sent.at == at
        }
    }

    fn lose(&mut self, number: u64, now: Time, tell: &mut impl FnMut(&LostSegment)) -> u64 {
        let (bytes, sent) = (self.bytes(number), *self.sent(number));
        self.sent(number).fate = Fate::Lost;
        self.lost.push_back(number);
        self.in_flight -= bytes;
        self.lost_bytes += bytes;
        tell(&LostSegment {
            now,
            bytes,
            in_flight: sent.in_flight,
            lost: self.lost_bytes - sent.lost_bytes,
            app_limited: sent.app_limited,
            delivered: self.delivered,
        });
        bytes
    }

    /// the RTO has expired: the first segment is lost, and what left more than an RTT and
    /// `window` ago. without a window all are
    pub fn expire(
        &mut self,
        now: Time,
        window: Option<Duration>,
        mut tell: impl FnMut(&LostSegment),
    ) {
        self.lost.clear();
        for number in self.una..self.end() {
            let sent = *self.sent(number);
            let late = window.is_none_or(|window| sent.at + self.rack_rtt + window <= now);
            let late = late || number == self.una;
            if sent.fate == Fate::Lost {
                self.lost.push_back(number);
            } else if sent.fate == Fate::InFlight && late {
                self.lose(number, now, &mut tell);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MSS: u64 = 1_000;

    fn at(us: u64) -> Time {
        Time::ZERO + Duration::from_us(us)
    }

    /// segments 0 to 9 of a long flow have left, 1 us apart
    fn ten() -> Board {
        let mut board = Board::new(MSS, 1 << 40, at(0));
        for number in 0..10 {
            let seq = board.next().unwrap();
            assert_eq!(seq, number * MSS);
            assert!(!board.leaves(seq, at(number)));
        }
        board
    }

    /// the ACK for segment `number`, which left once, 100 us later: `ack` segments in order
    /// and the block of those from `sack.0` to `sack.1`
    fn acknowledge(board: &mut Board, number: u64, ack: u64, sack: (u64, u64)) -> News {
        let (ts, sack) = (at(number), sack.0 * MSS..sack.1 * MSS);
        board.acknowledge(ts + Duration::from_us(100), ack * MSS, sack, ts)
    }

    /// by hand. the first ACK comes after 100 us and tells of 1 segment, the tenth after
    /// 109 us of 10. what left on the first ACK arrives 100 us later as the eleventh, and
    /// the ten since then took those 100 us
    #[test]
    fn a_rate_is_what_came_over_the_longer_of_two_times() {
        let mut board = ten();
        let rate = |news: News| news.sample.unwrap().rate;
        let first = acknowledge(&mut board, 0, 1, (0, 0));
        assert_eq!((first.delivered, rate(first)), (MSS, Rate::mbps(80)));
        assert!(!board.leaves(10 * MSS, at(100)));
        for number in 1..9 {
            acknowledge(&mut board, number, number + 1, (0, 0));
        }
        let tenth = acknowledge(&mut board, 9, 10, (0, 0));
        assert_eq!(rate(tenth), Rate::per(10 * MSS, Duration::from_us(109)));
        let next = board.acknowledge(at(200), 11 * MSS, 0..0, at(100));
        assert_eq!(rate(next), Rate::mbps(800));
        assert_eq!(next.sample.unwrap().prior_delivered, MSS);
        assert_eq!((board.in_flight(), board.delivered()), (0, 11 * MSS));
    }

    /// segment 0 is lost. one that left after it has arrived, and it is given a quarter of
    /// an RTT more, until three have. sent again and lost again, it is found by what left
    /// after that
    #[test]
    fn a_segment_is_lost_once_later_ones_have_arrived() {
        let mut board = ten();
        let window = |board: &Board| board.reordering_window(false, Duration::from_ms(1));
        acknowledge(&mut board, 1, 0, (1, 2));
        let quarter = window(&board);
        assert_eq!(quarter, Duration::from_us(25));
        assert_eq!(board.detect(at(101), quarter, |_| {}), (0, Some(at(125))));
        acknowledge(&mut board, 2, 0, (1, 3));
        acknowledge(&mut board, 3, 0, (1, 4));
        let window = window(&board);
        assert_eq!(board.detect(at(103), window, |_| {}), (MSS, None));
        assert_eq!(board.in_flight(), 6 * MSS);
        assert_eq!(board.next(), Some(0));
        assert!(board.leaves(0, at(103)));
        // and a new one after it
        assert_eq!(board.next(), Some(10 * MSS));
        board.leaves(10 * MSS, at(104));
        for number in 4..10 {
            acknowledge(&mut board, number, 0, (1, number + 1));
            assert_eq!(
                board.detect(at(100 + number), Duration::ZERO, |_| {}),
                (0, None)
            );
        }
        acknowledge(&mut board, 104, 0, (1, 11));
        assert_eq!(board.detect(at(204), Duration::ZERO, |_| {}), (MSS, None));
        assert_eq!((board.next(), board.in_flight()), (Some(0), 0));
    }

    /// what comes after a gap in the ACKs is not taken in twice, and a segment that comes
    /// late is reordering
    #[test]
    fn a_segment_arrives_once() {
        let mut board = ten();
        assert_eq!(acknowledge(&mut board, 2, 0, (2, 3)).delivered, MSS);
        assert_eq!(acknowledge(&mut board, 5, 0, (5, 6)).delivered, MSS);
        // the ACKs for 3 and 7 were lost
        assert_eq!(acknowledge(&mut board, 4, 0, (2, 6)).delivered, 2 * MSS);
        assert_eq!(acknowledge(&mut board, 8, 0, (2, 9)).delivered, 3 * MSS);
        assert_eq!(board.in_flight(), 3 * MSS);
        assert!(board.reordered && board.has_gap());
        assert_eq!(acknowledge(&mut board, 1, 0, (1, 9)).delivered, MSS);
        assert_eq!(acknowledge(&mut board, 0, 9, (0, 0)).delivered, MSS);
        assert!(!board.has_gap());
        assert_eq!(board.in_flight(), MSS);
    }

    /// an RTO takes the first for lost, and what left an RTT ago, not what left since
    #[test]
    fn an_rto_spares_what_has_just_left() {
        let mut board = ten();
        acknowledge(&mut board, 0, 1, (0, 0));
        board.leaves(10 * MSS, at(1_000));
        board.expire(at(1_050), Some(Duration::ZERO), |_| {});
        assert_eq!(board.in_flight(), MSS);
        let again = std::iter::from_fn(|| {
            let seq = board.next().filter(|seq| *seq < 11 * MSS)?;
            board.leaves(seq, at(1_051));
            Some(seq / MSS)
        });
        assert_eq!(again.collect::<Vec<_>>(), (1..10).collect::<Vec<_>>());
    }
}
