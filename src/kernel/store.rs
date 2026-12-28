//! where the bodies of messages are while the messages move

use std::num::NonZeroU32;

/// a body in the store of the thread that has its message
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Slot(NonZeroU32);

/// the slot given back last is the next to be taken: it is still in the cache
#[derive(Clone)]
pub struct Store<B> {
    bodies: Vec<Option<B>>,
    free: Vec<Slot>,
}

impl<B> Default for Store<B> {
    fn default() -> Store<B> {
        Store {
            bodies: Vec::new(),
            free: Vec::new(),
        }
    }
}

impl<B> Store<B> {
    #[inline(always)]
    fn at(slot: Slot) -> usize {
        slot.0.get() as usize - 1
    }

    #[inline(always)]
    pub fn put(&mut self, body: B) -> Slot {
        match self.free.pop() {
            Some(slot) => {
                self.bodies[Store::<B>::at(slot)] = Some(body);
                slot
            }
            None => self.grow(body),
        }
    }

    #[cold]
    fn grow(&mut self, body: B) -> Slot {
        self.bodies.push(Some(body));
        let count = u32::try_from(self.bodies.len())
            .ok()
            .and_then(NonZeroU32::new);
        Slot(count.expect("fewer than 2^32 messages have a body"))
    }

    /// each body once
    #[inline(always)]
    pub fn take(&mut self, slot: Slot) -> B {
        let body = self.bodies[Store::<B>::at(slot)].take();
        self.free.push(slot);
        body.expect("a body is taken once")
    }

    #[inline(always)]
    pub fn get(&self, slot: Slot) -> &B {
        let body = self.bodies[Store::<B>::at(slot)].as_ref();
        body.expect("a body is there until it is taken")
    }

    #[inline(always)]
    pub fn get_mut(&mut self, slot: Slot) -> &mut B {
        let body = self.bodies[Store::<B>::at(slot)].as_mut();
        body.expect("a body is there until it is taken")
    }

    /// bodies here
    pub fn len(&self) -> usize {
        self.bodies.len() - self.free.len()
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
}
