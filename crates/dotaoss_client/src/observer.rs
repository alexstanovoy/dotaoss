//! Hooks a client hangs on a session's fold, at fixed points inside it.

use core::convert::Infallible;

use dotaoss_proto::{EventKind, Tick, WorldView};

use crate::session::ClientSession;

/// Where an event batch came from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EventSource {
    /// The batch of a tick the client was sent in full.
    Live,
    /// The batch of a tick the server skipped for a slow client and told
    /// with the next snapshot.
    Skipped,
}

/// A client's own state, folded in step with the session's.
///
/// Every hook defaults to nothing. The session passes itself by reference
/// mid-fold, so a hook sees the state as it stands at its point: before the
/// snapshot's fold the session's current view is still the previous
/// snapshot.
pub trait Observer {
    type Error;

    /// Whether [`Self::prepare`] may mutate the incoming [`WorldView`]. When `false`,
    /// [`Self::prepare`] is skipped entirely and [`ClientSession::ingest_shared_tick`]
    /// retains the shared `Arc<SideRecord>` without cloning.
    const MODIFIES_VIEW: bool = true;

    /// Whether this observer handles skipped events or the folded snapshot. When `false`,
    /// the session skips these hooks and folds directly. Live event hooks still run when
    /// [`Self::OBSERVES_EVENTS`] is `true`.
    const OBSERVES_SNAPSHOT_FOLD: bool = true;

    /// Whether this observer handles live events in [`Self::on_events`]. When `false`
    /// alongside [`Self::OBSERVES_SNAPSHOT_FOLD`], the session folds without staging a rollback
    /// clone.
    const OBSERVES_EVENTS: bool = true;

    /// The validated snapshot, before anything of it is used: the client may
    /// reshape it (drop units and the aggro that names them, reorder or cut
    /// the loot), but not move its tick. The session checks what the fold
    /// relies on again after this (the bounds, the sorted units, the units
    /// the aggro names), and refuses a snapshot the edit left breaking it.
    fn prepare(&mut self, _view: &mut WorldView) -> Result<(), Self::Error> {
        Ok(())
    }

    /// The snapshot about to be folded; the session still holds the one before.
    fn before_snapshot(
        &mut self,
        _session: &ClientSession,
        _view: &WorldView,
    ) -> Result<(), Self::Error> {
        Ok(())
    }

    /// One tick's events, before they are folded.
    fn on_events(
        &mut self,
        _session: &ClientSession,
        _tick: Tick,
        _events: &[EventKind],
        _source: EventSource,
    ) -> Result<(), Self::Error> {
        Ok(())
    }

    /// The snapshot is folded: the session's current view is the new one.
    fn after_snapshot(&mut self, _session: &ClientSession) -> Result<(), Self::Error> {
        Ok(())
    }
}

impl Observer for () {
    type Error = Infallible;
    const MODIFIES_VIEW: bool = false;
    const OBSERVES_SNAPSHOT_FOLD: bool = false;
    const OBSERVES_EVENTS: bool = false;
}
