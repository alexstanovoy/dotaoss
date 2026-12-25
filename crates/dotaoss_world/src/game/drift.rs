//! Drift: carrying an order out finds what checking it ruled out.
//!
//! An order is checked by one piece of code and carried out by another. Where the types cannot make the two agree, what
//! carries it out answers a [`Drift`] instead of trusting the check, before it has changed anything. That is a bug of the
//! simulation, never of the player: tests, debug builds and the fuzzers stop at it, and a released server gives up the one
//! action, logs an error, counts it ([`crate::Match::drifts`]) and plays the match on.

use dotaoss_proto::SlotId;

use crate::game::World;

/// Whether a drift stops the process, so that nobody overlooks it.
const LOUD: bool = cfg!(any(test, debug_assertions, fuzzing));

/// The drifts of one match that are logged: a bug that strikes every tick must not fill the disk.
const MAX_LOGGED: u64 = 64;

/// What was found, against what the check of the order had said.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[must_use = "a drift is noted, and what it belongs to is given up"]
pub struct Drift(&'static str);

impl Drift {
    /// The world changed after an order was checked, so its check says nothing any more.
    pub(crate) const STALE: Self = Self("the world changed since the order was checked");

    pub(crate) const fn new(what: &'static str) -> Self {
        Self(what)
    }
}

impl core::fmt::Display for Drift {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.write_str(self.0)
    }
}

/// Who gave an order, and the number they gave it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct OrderTag {
    pub giver: SlotId,
    pub seq: u32,
}

/// The drifts of a match so far. Nothing in the simulation reads them, so they are no part of its fingerprint.
#[derive(Clone, Debug, Default)]
pub(crate) struct Drifts {
    count: u64,
    /// The order being carried out, for the log; none while the tick runs by itself.
    order: Option<OrderTag>,
    /// Has a test see what a released server does.
    #[cfg(test)]
    released: bool,
}

impl Drifts {
    pub(crate) const fn count(&self) -> u64 {
        self.count
    }

    /// Has drifts be dropped, logged and counted from here on, as a released server does.
    #[cfg(test)]
    pub(crate) fn as_released(&mut self) {
        self.released = true;
    }

    fn loud(&self) -> bool {
        #[cfg(test)]
        if self.released {
            return false;
        }
        LOUD
    }

    #[cold]
    #[inline(never)]
    pub(crate) fn note(&mut self, drift: Drift, tick: u32) {
        let (seat, seq) = self
            .order
            .map(|order| (order.giver.index(), order.seq))
            .unzip();
        if self.loud() {
            panic!("drift at tick {tick}, seat {seat:?}, order {seq:?}: {drift}");
        }
        self.count = self.count.saturating_add(1);
        if self.count <= MAX_LOGGED {
            tracing::error!(tick, seat, seq, what = %drift, drifts = self.count, "an order drifted from its check");
        }
    }
}

impl World {
    /// Notes a drift: the action it belongs to is given up.
    #[cold]
    pub(crate) fn note_drift(&mut self, drift: Drift) {
        self.drifts.note(drift, self.tick);
    }

    /// The value of an action that went as its check said, or nothing, the drift noted.
    pub(crate) fn heed<T>(&mut self, outcome: Result<T, Drift>) -> Option<T> {
        match outcome {
            Ok(value) => Some(value),
            Err(drift) => {
                self.note_drift(drift);
                None
            }
        }
    }

    /// Runs `carry` as the carrying out of the order `tag` tells of.
    pub(crate) fn with_order_in_hand<T>(
        &mut self,
        tag: OrderTag,
        carry: impl FnOnce(&mut Self) -> T,
    ) -> T {
        let outer = self.drifts.order.replace(tag);
        let carried = carry(self);
        self.drifts.order = outer;
        carried
    }
}
