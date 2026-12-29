//! what a host keeps for each host it has a connection with

use crate::model::HostId;
use std::collections::BTreeMap;

#[derive(Clone)]
pub(super) struct Peers<P> {
    places: BTreeMap<HostId, u32>,
    all: Vec<Box<P>>,
    /// asked for last. packets of one peer often come one after the other
    last: (HostId, u32),
}

impl<P> Default for Peers<P> {
    fn default() -> Peers<P> {
        Peers {
            places: BTreeMap::new(),
            all: Vec::new(),
            last: (HostId(u32::MAX), 0),
        }
    }
}

impl<P> Peers<P> {
    #[inline(always)]
    fn place(&self, host: HostId) -> Option<u32> {
        match self.last {
            (last, place) if last == host => Some(place),
            _ => self.places.get(&host).copied(),
        }
    }

    pub fn get(&self, host: HostId) -> Option<&P> {
        Some(&self.all[self.place(host)? as usize])
    }

    #[inline(always)]
    pub fn get_mut(&mut self, host: HostId) -> Option<&mut P> {
        let place = self.place(host)?;
        self.last = (host, place);
        Some(&mut self.all[place as usize])
    }

    #[inline(always)]
    pub fn get_or_make(&mut self, host: HostId, make: impl FnOnce() -> P) -> &mut P {
        let place = self.place(host).unwrap_or_else(|| {
            let place = self.all.len() as u32;
            self.places.insert(host, place);
            self.all.push(Box::new(make()));
            place
        });
        self.last = (host, place);
        &mut self.all[place as usize]
    }
}
