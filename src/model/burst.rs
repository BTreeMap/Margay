//! the least a transport can be: each message goes out as full frames, as fast
//! as the wire takes them. no acknowledgement and no recovery. for tests of
//! ports and switches, and as a pattern for a real transport

use super::frame::{Address, Ecn, Frame};
use super::host::{Nic, Transport};
use crate::kernel::{Duration, Time};
use std::collections::{BTreeMap, VecDeque};

/// sends messages one after another, counts what arrives
#[derive(Clone)]
pub struct Burst {
    /// length of a full frame
    frame: u32,
    /// of which headers
    header: u32,
    class: u8,
    /// a new path for every frame, or one path per message
    spray: bool,
    waiting: VecDeque<(Message, Time)>,
    sent: u32,
    /// per sender and message: payload bytes, frames whole, frames trimmed
    arrived: BTreeMap<(Address, u32), (u64, u64, u64)>,
}

/// a message to send
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct Message {
    /// receiver
    pub to: Address,
    /// number of the message at its sender
    pub flow: u32,
    /// payload
    pub bytes: u64,
}

/// header of a frame of a message
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct Part {
    flow: u32,
    payload: u32,
    last: bool,
    /// when the message was given to its sender
    began: Time,
}

/// written when the last frame of a message arrives
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Received {
    /// sender
    pub from: Address,
    /// number of the message at its sender
    pub flow: u32,
    /// payload that arrived
    pub bytes: u64,
    /// frames that arrived whole
    pub whole: u64,
    /// frames that arrived without payload
    pub trimmed: u64,
    /// from the message's start to its last frame
    pub took: Duration,
}

impl Burst {
    /// frames of `frame` bytes with `header` bytes of headers, queued in `class`
    pub fn new(frame: u32, header: u32, class: u8, spray: bool) -> Burst {
        assert!(header < frame, "a frame longer than its headers");
        Burst {
            frame,
            header,
            class,
            spray,
            waiting: VecDeque::new(),
            sent: 0,
            arrived: BTreeMap::new(),
        }
    }

    /// of message `flow` from `from`: payload bytes, frames whole, frames trimmed
    pub fn arrived(&self, from: Address, flow: u32) -> (u64, u64, u64) {
        self.arrived.get(&(from, flow)).copied().unwrap_or_default()
    }

    fn next(&mut self, nic: &mut Nic<Burst>) {
        let Some((message, began)) = self.waiting.front_mut() else {
            return;
        };
        let payload = message.bytes.min(u64::from(self.frame - self.header)) as u32;
        message.bytes -= u64::from(payload);
        let frame = Frame {
            to: message.to,
            from: nic.address(),
            bytes: self.header + payload,
            entropy: if self.spray { self.sent } else { message.flow },
            class: self.class,
            ecn: Ecn::Capable,
            trimmable: true,
            trimmed: false,
            header: Part {
                flow: message.flow,
                payload,
                last: message.bytes == 0,
                began: *began,
            },
        };
        if message.bytes == 0 {
            self.waiting.pop_front();
        }
        self.sent = self.sent.wrapping_add(1);
        nic.send(frame);
        if !self.waiting.is_empty() {
            nic.pull();
        }
    }
}

impl Transport for Burst {
    type Header = Part;
    type Wake = ();
    type Start = Message;
    type Record = Received;

    fn start(&mut self, message: Message, nic: &mut Nic<Burst>) {
        self.waiting.push_back((message, nic.now()));
        if self.waiting.len() == 1 && nic.backlog() == 0 {
            self.next(nic);
        }
    }

    fn receive(&mut self, frame: Frame<Part>, nic: &mut Nic<Burst>) {
        let Part {
            flow,
            payload,
            last,
            began,
        } = frame.header;
        let (bytes, whole, trimmed) = self.arrived.entry((frame.from, flow)).or_default();
        match frame.trimmed {
            true => *trimmed += 1,
            false => (*bytes, *whole) = (*bytes + u64::from(payload), *whole + 1),
        }
        if last {
            let (bytes, whole, trimmed) = (*bytes, *whole, *trimmed);
            let (from, took) = (frame.from, nic.now() - began);
            nic.record(|| Received {
                from,
                flow,
                bytes,
                whole,
                trimmed,
                took,
            });
        }
    }

    fn wake(&mut self, _: (), _: &mut Nic<Burst>) {}

    fn ready(&mut self, nic: &mut Nic<Burst>) {
        self.next(nic);
    }
}
