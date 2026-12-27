//! Drift: carrying an order out finds what checking it ruled out.
//!
//! An order is checked by one piece of code and carried out by another. Where the types cannot make the two agree, what
//! carries it out answers a [`Drift`] instead of trusting the check, before it has changed anything. That is a bug of the
//! simulation, never of the player: tests, debug builds and the fuzzers stop at it, and a released server gives up the one
//! action, logs an error, counts it ([`crate::Match::drifts`]) and plays the match on.

use std::collections::BTreeMap;

use dotaoss_proto::SlotId;

use crate::game::World;

/// Whether a drift stops the process, so that nobody overlooks it. `test` is set only for this crate's own unit tests:
/// `debug_assertions` has the `test-release` profile stop too, for the integration tests, the scenarios and the server's tests
/// link this crate as a library. The `release` and `bench` profiles have neither, so a released server drops, logs and counts.
const LOUD: bool = cfg!(any(test, debug_assertions, fuzzing));

/// The drifts of one match that are logged: a bug that strikes every tick must not fill the disk.
const MAX_LOGGED: u64 = 64;

/// The counter of drifts, by the kind of order (`order`): what [`crate::Match::drifts_by_order`] answers and the log carries.
pub const DRIFT_COUNTER: &str = "world_apply_drift_total";

/// The `order` of a drift that belongs to no order: one found as the tick runs by itself.
const NO_ORDER: &str = "none";

/// What was found, against what the check of the order had said.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[must_use = "a drift is noted, and what it belongs to is given up"]
pub struct Drift(&'static str);

impl Drift {
    /// The world changed after an order was checked, so its check says nothing any more.
    pub const STALE: Self = Self("the world changed since the order was checked");

    pub const fn new(what: &'static str) -> Self {
        Self(what)
    }
}

impl core::fmt::Display for Drift {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.write_str(self.0)
    }
}

/// Who gave an order, the number they gave it, and what kind of order it is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct OrderTag {
    pub giver: SlotId,
    pub seq: u32,
    /// [`WorldOrder::label`](crate::game::WorldOrder::label) of the order.
    pub label: &'static str,
}

/// The drifts of a match so far. Nothing in the simulation reads them, so they are no part of its fingerprint.
#[derive(Clone, Debug, Default)]
pub struct Drifts {
    count: u64,
    /// How many of them each kind of order had, by its label: 27 at most. It takes no memory until there is one.
    by_order: BTreeMap<&'static str, u64>,
    /// The order being carried out, for the log; none while the tick runs by itself.
    order: Option<OrderTag>,
    /// Has a test see what a released server does.
    #[cfg(any(test, feature = "testing"))]
    released: bool,
}

impl Drifts {
    pub const fn count(&self) -> u64 {
        self.count
    }

    /// The drifts of each kind of order that had one, in the order of their labels.
    pub const fn by_order(&self) -> &BTreeMap<&'static str, u64> {
        &self.by_order
    }

    /// Has drifts be dropped, logged and counted from here on, as a released server does.
    #[cfg(any(test, feature = "testing"))]
    pub fn as_released(&mut self) {
        self.released = true;
    }

    fn loud(&self) -> bool {
        #[cfg(any(test, feature = "testing"))]
        if self.released {
            return false;
        }
        LOUD
    }

    #[cold]
    #[inline(never)]
    pub fn note(&mut self, drift: Drift, tick: u32) {
        let (seat, seq) = self
            .order
            .map(|order| (order.giver.index(), order.seq))
            .unzip();
        if self.loud() {
            panic!("drift at tick {tick}, seat {seat:?}, order {seq:?}: {drift}");
        }
        let order = self.order.map_or(NO_ORDER, |order| order.label);
        self.count = self.count.saturating_add(1);
        let counted = self.by_order.entry(order).or_default();
        *counted = counted.saturating_add(1);
        if self.count <= MAX_LOGGED {
            tracing::error!(
                tick, seat, seq, order, what = %drift, { DRIFT_COUNTER } = *counted, drifts = self.count,
                "apply drift"
            );
        }
    }
}

impl World {
    /// Notes a drift: the action it belongs to is given up.
    #[cold]
    pub fn note_drift(&mut self, drift: Drift) {
        self.drifts.note(drift, self.tick);
    }

    /// The value of an action that went as its check said, or nothing, the drift noted.
    pub fn heed<T>(&mut self, outcome: Result<T, Drift>) -> Option<T> {
        match outcome {
            Ok(value) => Some(value),
            Err(drift) => {
                self.note_drift(drift);
                None
            }
        }
    }

    /// Runs `carry` as the carrying out of the order `tag` tells of.
    pub fn with_order_in_hand<T>(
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
