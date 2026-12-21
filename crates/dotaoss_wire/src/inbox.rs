//! The messages a browser link holds for the app between two frames.
//!
//! A browser socket cannot be told to stop reading, and a page that is hidden or minimised draws no
//! frames, so nothing drains the inbox for as long as it stays so. Closing the link at some size
//! would lose the match of whoever switched tabs for a minute. Instead a tick that a newer one
//! overtakes before the app took it is folded into the newer snapshot's
//! [`WorldView::skipped_ticks`]: states are skipped, and every skipped tick's events are given to
//! the same observers, in order, as live ones (a test hides a page across a kill, a purchase and a
//! level-up and compares the client with one that saw everything).
//!
//! The one bound is [`MAX_SKIPPED_TICKS`] ticks (30 s of play) of events, and a byte cap on what
//! is held; past either, the events of the oldest ticks are let go and the link stays. This is
//! NOT what the server does: its outbox keeps every event of a slow peer and aborts the peer that
//! skips more than the same bound, because a server can stop writing and a browser cannot stop
//! reading. A snapshot restates the whole world (positions, health, items, levels, gold, deaths),
//! so after a long absence the world is exact. What only events tell is lost for the span let go:
//! the session's last-observation records (attack, cast, damage, restoration, death with its killer
//! and bounty), its recent-events history, a front end's own counts built from them (kill
//! streaks) and the cues and feed lines of that time. A window away for longer than the bound has
//! its match kept and these short; when the link does end after an absence the player is told how
//! long it was and the bound (`LinkEnd::WindowAway`).
//!
//! What is held stays bounded by messages and by bytes, counted as it is held; the messages that
//! cannot be folded have the caps.

use dotaoss_proto::{EventKind, MAX_SKIPPED_TICKS, ServerMsg, SkippedTick, Team, Tick, WorldView};

use crate::weight::{message_weight, skipped_cost};

/// Messages held for the app at most; past them the link closes.
pub(crate) const MAX_INBOX: usize = 1024;
/// Bytes held for the app at most, counted by the larger of wire payload length and decoded heap
/// weight, past which the link closes as well.
pub(crate) const MAX_INBOX_BYTES: usize = 16 * 1024 * 1024;
/// Public view of [`MAX_INBOX`] for transport tests and fuzz oracles.
#[cfg(any(test, feature = "test-support"))]
pub const MAX_INBOX_ENTRIES: usize = MAX_INBOX;
/// Public view of [`MAX_INBOX_BYTES`] for transport tests and fuzz oracles.
#[cfg(any(test, feature = "test-support"))]
pub const MAX_INBOX_HELD_BYTES: usize = MAX_INBOX_BYTES;
/// Half of [`MAX_INBOX_BYTES`], where folding begins before the byte cap is reached.
const FOLD_BYTES: usize = MAX_INBOX_BYTES >> 1;
/// Messages held from which a new snapshot takes the previous one in. A page that draws every
/// frame never holds this many, so its ticks arrive whole as they were sent.
const FOLD_FROM: usize = 64;

/// The inbox is past its caps with messages that cannot be folded.
#[derive(Debug, PartialEq, Eq)]
pub struct InboxOverflow;

/// One message held, with its payload bytes and the bytes of the folded ticks' events it carries.
pub(crate) struct Entry<M> {
    message: M,
    own: usize,
    carried: usize,
    /// True when this entry repeated a tick already received (for example, a pause update after
    /// the tick's live frame); folding an advancing tick over it must not emit a duplicate
    /// `SkippedTick`.
    repeat: bool,
}

impl<M> Entry<M> {
    fn size(&self) -> usize {
        self.own.saturating_add(self.carried)
    }

    #[cfg(all(test, kani))]
    pub(crate) fn kani_dummy(message: M) -> Self {
        Self {
            message,
            own: 0,
            carried: 0,
            repeat: false,
        }
    }
}

/// Sequence storage backing [`InboxCore`]: `Vec<Entry<M>>` in production, fixed stack storage in
/// bounded proofs so the exact admission/folding/shedding core is verified without heap `memmove`.
pub(crate) trait EntryStore<M>: Default {
    fn len(&self) -> usize;
    fn as_slice(&self) -> &[Entry<M>];
    fn as_mut_slice(&mut self) -> &mut [Entry<M>];
    fn push(&mut self, entry: Entry<M>);
    fn remove(&mut self, index: usize) -> Option<Entry<M>>;
    fn drain_messages(&mut self) -> Vec<M>;
}

impl<M> EntryStore<M> for Vec<Entry<M>> {
    fn len(&self) -> usize {
        Vec::len(self)
    }

    fn as_slice(&self) -> &[Entry<M>] {
        Vec::as_slice(self)
    }

    fn as_mut_slice(&mut self) -> &mut [Entry<M>] {
        Vec::as_mut_slice(self)
    }

    fn push(&mut self, entry: Entry<M>) {
        Vec::push(self, entry);
    }

    fn remove(&mut self, index: usize) -> Option<Entry<M>> {
        // `Vec::remove` would bring its panic along, which the compiler cannot tell is out of reach.
        let from_here = self.get_mut(index..).filter(|rest| !rest.is_empty())?;
        from_here.rotate_left(1);
        self.pop()
    }

    fn drain_messages(&mut self) -> Vec<M> {
        self.drain(..).map(|entry| entry.message).collect()
    }
}

/// Pure payload interface separating [`InboxCore`]'s bounded folding/shedding state machine from
/// [`ServerMsg`]'s concrete view representation.
pub(crate) trait InboxPayload: Sized {
    type Skipped;
    type SkippedBuf;
    type Events;

    fn weight(&self) -> usize;
    fn skipped_item_cost(skipped: &Self::Skipped) -> usize;

    /// Returns `(tick, viewer, has_pause, events_empty)` when this message is an atomic tick.
    fn tick_meta(&self) -> Option<(Tick, Option<Team>, bool, bool)>;
    fn skipped_slice(&self) -> &[Self::Skipped];
    fn take_skipped(&mut self) -> Self::SkippedBuf;
    fn set_skipped(&mut self, skipped: Self::SkippedBuf);
    fn drain_skipped(&mut self, count: usize);

    fn into_tick_parts(self) -> Option<(Tick, Self::SkippedBuf, Self::Events)>;
    fn make_skipped(tick: Tick, events: Self::Events) -> Self::Skipped;

    fn buf_slice(buf: &Self::SkippedBuf) -> &[Self::Skipped];
    fn buf_push(buf: &mut Self::SkippedBuf, item: Self::Skipped);
    fn buf_drain_prefix(buf: &mut Self::SkippedBuf, count: usize);
    fn buf_extend(buf: &mut Self::SkippedBuf, extra: Self::SkippedBuf);
}

#[cfg(test)]
fn tick_view_ref(message: &ServerMsg) -> Option<(&WorldView, &[EventKind])> {
    match message {
        ServerMsg::Tick(record) => Some((&record.view, &record.events)),
        ServerMsg::Spectate(record) => Some((&record.view, &record.events)),
        _ => None,
    }
}

fn tick_view_mut(message: &mut ServerMsg) -> Option<(&mut WorldView, &mut Vec<EventKind>)> {
    match message {
        ServerMsg::Tick(record) => Some((&mut record.view, &mut record.events)),
        ServerMsg::Spectate(record) => Some((&mut record.view, &mut record.events)),
        _ => None,
    }
}

fn into_tick_view(message: ServerMsg) -> Option<(WorldView, Vec<EventKind>)> {
    match message {
        ServerMsg::Tick(record) => Some((record.view, record.events)),
        ServerMsg::Spectate(record) => Some((record.view, record.events)),
        _ => None,
    }
}

/// Drops the first `count` ticks. There are never fewer, which the compiler cannot tell: without the
/// bound it would keep the panic of `drain`.
fn drop_oldest(ticks: &mut Vec<SkippedTick>, count: usize) {
    ticks.drain(..count.min(ticks.len()));
}

impl InboxPayload for ServerMsg {
    type Skipped = SkippedTick;
    type SkippedBuf = Vec<SkippedTick>;
    type Events = Vec<EventKind>;

    fn weight(&self) -> usize {
        message_weight(self)
    }

    fn skipped_item_cost(skipped: &Self::Skipped) -> usize {
        skipped_cost(skipped)
    }

    fn tick_meta(&self) -> Option<(Tick, Option<Team>, bool, bool)> {
        let (view, events) = match self {
            ServerMsg::Tick(record) => (&record.view, &record.events),
            ServerMsg::Spectate(record) => (&record.view, &record.events),
            _ => return None,
        };
        Some((
            view.tick,
            view.viewer,
            view.pause.is_some(),
            events.is_empty(),
        ))
    }

    fn skipped_slice(&self) -> &[Self::Skipped] {
        match self {
            ServerMsg::Tick(record) => &record.view.skipped_ticks,
            ServerMsg::Spectate(record) => &record.view.skipped_ticks,
            _ => &[],
        }
    }

    fn take_skipped(&mut self) -> Self::SkippedBuf {
        tick_view_mut(self).map_or_else(Vec::new, |(view, _)| {
            std::mem::take(&mut view.skipped_ticks)
        })
    }

    fn set_skipped(&mut self, skipped: Self::SkippedBuf) {
        if let Some((view, _)) = tick_view_mut(self) {
            view.skipped_ticks = skipped;
        }
    }

    fn drain_skipped(&mut self, count: usize) {
        if let Some((view, _)) = tick_view_mut(self) {
            drop_oldest(&mut view.skipped_ticks, count);
        }
    }

    fn into_tick_parts(self) -> Option<(Tick, Self::SkippedBuf, Self::Events)> {
        let (view, events) = into_tick_view(self)?;
        Some((view.tick, view.skipped_ticks, events))
    }

    fn make_skipped(tick: Tick, events: Self::Events) -> Self::Skipped {
        SkippedTick { tick, events }
    }

    fn buf_slice(buf: &Self::SkippedBuf) -> &[Self::Skipped] {
        buf.as_slice()
    }

    fn buf_push(buf: &mut Self::SkippedBuf, item: Self::Skipped) {
        buf.push(item);
    }

    fn buf_drain_prefix(buf: &mut Self::SkippedBuf, count: usize) {
        drop_oldest(buf, count);
    }

    fn buf_extend(buf: &mut Self::SkippedBuf, extra: Self::SkippedBuf) {
        buf.extend(extra);
    }
}

/// Metadata of an incoming atomic tick being folded into older held ticks.
struct FoldContext {
    tick: Tick,
    viewer: Option<Team>,
    has_pause: bool,
    events_empty: bool,
    own: usize,
}

/// Core bounded folding/shedding state machine behind [`Inbox`].
pub(crate) struct InboxCore<
    M,
    S = Vec<Entry<M>>,
    const MAX_ENTRIES: usize = MAX_INBOX,
    const FOLD_AT: usize = FOLD_FROM,
    const MAX_SKIPPED: usize = MAX_SKIPPED_TICKS,
> {
    entries: S,
    held: usize,
    /// The first tick is the state the app starts from and is never folded away, as the server
    /// keeps the first tick it queues.
    first_tick: Option<Tick>,
    /// Highest tick ever accepted, kept across `take_all` so a pause update for an already
    /// delivered tick is still recognised as a repeat.
    last_tick: Option<Tick>,
    /// Messages ever held, so that a caller can tell whether one came in.
    received: u64,
    _marker: std::marker::PhantomData<M>,
}

impl<M, S: Default, const MAX_ENTRIES: usize, const FOLD_AT: usize, const MAX_SKIPPED: usize>
    Default for InboxCore<M, S, MAX_ENTRIES, FOLD_AT, MAX_SKIPPED>
{
    fn default() -> Self {
        Self {
            entries: S::default(),
            held: 0,
            first_tick: None,
            last_tick: None,
            received: 0,
            _marker: std::marker::PhantomData,
        }
    }
}

impl<
    M: InboxPayload,
    S: EntryStore<M>,
    const MAX_ENTRIES: usize,
    const FOLD_AT: usize,
    const MAX_SKIPPED: usize,
> InboxCore<M, S, MAX_ENTRIES, FOLD_AT, MAX_SKIPPED>
{
    pub(crate) fn received(&self) -> u64 {
        self.received
    }

    pub(crate) fn push(&mut self, message: M) -> Result<(), InboxOverflow> {
        let own = message.weight();
        let mut entry = Entry {
            message,
            own,
            carried: 0,
            repeat: false,
        };
        let mut next_last_tick = self.last_tick;
        if let Some((tick, viewer, has_pause, events_empty)) = entry.message.tick_meta() {
            self.first_tick.get_or_insert(tick);
            entry.repeat = self.last_tick == Some(tick);
            if self.last_tick.is_none_or(|prev| tick > prev) {
                next_last_tick = Some(tick);
            }
            if self.is_filling() {
                entry.carried = self.fold_previous_into(
                    &mut entry.message,
                    FoldContext {
                        tick,
                        viewer,
                        has_pause,
                        events_empty,
                        own,
                    },
                    &mut entry.repeat,
                );
            }
        }
        let size = entry.size();
        let projected = self.held.saturating_add(size);
        if self.entries.len() < MAX_ENTRIES
            && size <= MAX_INBOX_BYTES
            && projected > MAX_INBOX_BYTES
        {
            self.shed_skipped(projected.saturating_sub(MAX_INBOX_BYTES));
        }
        if self.entries.len() >= MAX_ENTRIES || self.held.saturating_add(size) > MAX_INBOX_BYTES {
            return Err(InboxOverflow);
        }
        self.last_tick = next_last_tick;
        self.held = self.held.saturating_add(size);
        self.received = self.received.saturating_add(1);
        self.entries.push(entry);
        Ok(())
    }

    pub(crate) fn take_all(&mut self) -> Vec<M> {
        self.held = 0;
        self.entries.drain_messages()
    }

    #[cfg(all(test, kani))]
    pub(crate) fn kani_len(&self) -> usize {
        self.entries.len()
    }

    #[cfg(all(test, kani))]
    pub(crate) fn kani_held(&self) -> usize {
        self.held
    }

    #[cfg(all(test, kani))]
    pub(crate) fn kani_sum_sizes(&self) -> usize {
        let mut sum = 0usize;
        for entry in self.entries.as_slice() {
            sum = sum.saturating_add(entry.size());
        }
        sum
    }

    /// Whether every entry's `carried` is the summed cost of the skipped ticks it holds. Exact
    /// while no message arrives with skipped ticks of its own, which its weight already counts.
    #[cfg(all(test, kani))]
    pub(crate) fn kani_carried_matches_skipped(&self) -> bool {
        self.entries.as_slice().iter().all(|entry| {
            let mut cost = 0usize;
            for skipped in entry.message.skipped_slice() {
                cost = cost.saturating_add(M::skipped_item_cost(skipped));
            }
            entry.carried == cost
        })
    }

    #[cfg(all(test, kani))]
    pub(crate) fn kani_max_skipped_len(&self) -> usize {
        let mut best = 0usize;
        for entry in self.entries.as_slice() {
            best = best.max(entry.message.skipped_slice().len());
        }
        best
    }

    fn is_filling(&self) -> bool {
        self.entries.len() >= FOLD_AT || self.held >= FOLD_BYTES
    }

    /// Takes the latest held atomic tick out and folds it into `newer`'s skipped ticks,
    /// before the ones `newer` came with; returns the bytes the ticks put there are counted as.
    fn fold_previous_into(
        &mut self,
        newer: &mut M,
        ctx: FoldContext,
        newer_repeat: &mut bool,
    ) -> usize {
        let Some(at) = self.entries.as_slice().iter().rposition(|entry| {
            entry
                .message
                .tick_meta()
                .is_some_and(|(tick, _, _, _)| Some(tick) != self.first_tick)
        }) else {
            return 0;
        };
        let same_tick_pause = match self
            .entries
            .as_slice()
            .get(at)
            .and_then(|entry| entry.message.tick_meta())
        {
            Some((tick, viewer, _, _)) if viewer == ctx.viewer && tick < ctx.tick => false,
            Some((tick, viewer, has_pause, events_empty))
                if viewer == ctx.viewer
                    && tick == ctx.tick
                    && events_empty
                    && ctx.events_empty
                    && (has_pause || ctx.has_pause) =>
            {
                true
            }
            _ => return 0,
        };
        let Some(older) = self.entries.remove(at) else {
            return 0;
        };
        let released = older.size();
        debug_assert!(
            self.held >= released,
            "the inbox counts {} bytes held and takes out {released}",
            self.held
        );
        self.held = self.held.saturating_sub(released);
        let older_repeat = older.repeat;
        let Some((older_tick, mut folded, older_events)) = older.message.into_tick_parts() else {
            return 0;
        };
        if same_tick_pause {
            *newer_repeat = older_repeat;
        } else if !older_repeat {
            M::buf_push(&mut folded, M::make_skipped(older_tick, older_events));
        }
        let arrived = newer.take_skipped();
        let arrived_len = M::buf_slice(&arrived).len();
        let mut cost: usize = M::buf_slice(&folded)
            .iter()
            .map(M::skipped_item_cost)
            .fold(0usize, usize::saturating_add);
        let mut dropped = 0usize;
        while let Some(oldest) = M::buf_slice(&folded).get(dropped) {
            let remaining = M::buf_slice(&folded).len().saturating_sub(dropped);
            let total_ticks = remaining.saturating_add(arrived_len);
            let total_bytes = self.held.saturating_add(ctx.own).saturating_add(cost);
            if total_ticks <= MAX_SKIPPED && total_bytes <= MAX_INBOX_BYTES {
                break;
            }
            let oldest_cost = M::skipped_item_cost(oldest);
            debug_assert!(
                cost >= oldest_cost,
                "folded skipped cost {cost} underflowed removing {oldest_cost}"
            );
            cost = cost.saturating_sub(oldest_cost);
            dropped = dropped.saturating_add(1);
        }
        M::buf_drain_prefix(&mut folded, dropped);
        M::buf_extend(&mut folded, arrived);
        newer.set_skipped(folded);
        cost
    }

    /// Drops the oldest folded ticks' events from held ticks to free at least `needed` bytes.
    fn shed_skipped(&mut self, mut needed: usize) {
        for entry in self.entries.as_mut_slice() {
            if needed == 0 {
                break;
            }
            if entry.carried == 0 {
                continue;
            }
            if entry.message.tick_meta().is_none() {
                continue;
            }
            let mut dropped = 0usize;
            let mut freed = 0usize;
            let skipped = entry.message.skipped_slice();
            while let Some(item) = skipped.get(dropped) {
                if freed >= needed {
                    break;
                }
                let cost = M::skipped_item_cost(item);
                if cost > entry.carried.saturating_sub(freed) {
                    break;
                }
                freed = freed.saturating_add(cost);
                dropped = dropped.saturating_add(1);
            }
            if dropped > 0 {
                entry.message.drain_skipped(dropped);
                debug_assert!(
                    entry.carried >= freed,
                    "entry carried {} bytes, shedding {freed}",
                    entry.carried
                );
                debug_assert!(
                    self.held >= freed,
                    "inbox held {} bytes, shedding {freed}",
                    self.held
                );
                entry.carried = entry.carried.saturating_sub(freed);
                self.held = self.held.saturating_sub(freed);
                needed = needed.saturating_sub(freed);
            }
        }
    }
}

/// What the app has not taken yet, in the order it came.
#[derive(Default)]
pub struct Inbox {
    core: InboxCore<ServerMsg>,
}

impl Inbox {
    /// Number of messages accepted so far, including messages since drained or folded.
    pub fn received(&self) -> u64 {
        self.core.received()
    }

    /// Holds `message`; an atomic tick first takes in the one before it when the inbox has filled up.
    pub fn push(&mut self, message: ServerMsg) -> Result<(), InboxOverflow> {
        self.core.push(message)
    }

    /// Everything held, oldest first.
    pub fn take_all(&mut self) -> Vec<ServerMsg> {
        self.core.take_all()
    }

    #[cfg(any(test, feature = "test-support"))]
    #[must_use]
    pub fn len(&self) -> usize {
        self.core.entries.len()
    }

    #[cfg(any(test, feature = "test-support"))]
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.core.entries.is_empty()
    }

    #[cfg(any(test, feature = "test-support"))]
    #[must_use]
    pub fn held(&self) -> usize {
        self.core.held
    }
}

#[cfg(test)]
mod tests {
    use dotaoss_proto::{
        EntityId, EventKind, FullRecord, GoldAward, GoldAwardKind, ItemId, SlotId, Team,
    };

    use super::*;
    use crate::weight::event_cost;

    fn tick_msg(tick: u32, count: usize) -> ServerMsg {
        ServerMsg::Spectate(Box::new(FullRecord {
            tick: Tick::new(tick),
            view: WorldView {
                tick: Tick::new(tick),
                ..Default::default()
            },
            events: vec![
                EventKind::ItemUsed {
                    caster: None,
                    item: ItemId::PHASE_BOOTS,
                    at: None,
                    target: None,
                };
                count
            ],
        }))
    }

    fn snapshot(tick: u32) -> ServerMsg {
        tick_msg(tick, 0)
    }

    fn push_ticks(inbox: &mut Inbox, ticks: std::ops::RangeInclusive<u32>) {
        for tick in ticks {
            inbox.push(tick_msg(tick, 1)).expect("room");
        }
    }

    fn snapshots(taken: &[ServerMsg]) -> Vec<&WorldView> {
        taken
            .iter()
            .filter_map(|message| tick_view_ref(message).map(|(view, _)| view))
            .collect()
    }

    #[test]
    fn a_page_that_keeps_up_gets_every_tick_whole() {
        let mut inbox = Inbox::default();
        push_ticks(&mut inbox, 1..=10);
        assert_eq!(
            inbox.received(),
            10,
            "every atomic tick is counted as it comes"
        );
        let taken = inbox.take_all();
        assert_eq!(taken.len(), 10, "ten atomic ticks");
        assert!(
            snapshots(&taken)
                .iter()
                .all(|view| view.skipped_ticks.is_empty()),
            "nothing is folded while the app keeps up"
        );
    }

    #[test]
    fn a_hidden_page_for_far_longer_than_the_inbox_holds_keeps_the_link_and_the_latest_events() {
        let mut inbox = Inbox::default();
        let ticks = u32::try_from(MAX_INBOX).expect("a small cap") * 5;
        for tick in 1..=ticks {
            inbox.push(tick_msg(tick, 1)).expect("the link stays open");
        }
        assert_eq!(inbox.len(), FOLD_FROM, "what is held stays bounded");
        let taken = inbox.take_all();
        let views = snapshots(&taken);
        let last = views.last().expect("a snapshot");
        assert_eq!(last.tick, Tick::new(ticks), "the latest state is there");
        let skipped: Vec<u32> = last
            .skipped_ticks
            .iter()
            .map(|tick| tick.tick.index())
            .collect();
        assert_eq!(
            skipped.len(),
            MAX_SKIPPED_TICKS,
            "bounded as the server's own skipping"
        );
        assert_eq!(skipped.last(), Some(&(ticks - 1)), "up to the tick before");
        assert!(
            last.skipped_ticks.iter().all(|tick| tick.events.len() == 1),
            "with its events"
        );
    }

    #[test]
    fn the_events_of_a_folded_tick_ride_in_the_newer_snapshot_in_order() {
        let mut inbox = Inbox::default();
        push_ticks(&mut inbox, 1..=(u32::try_from(FOLD_FROM).expect("small")));
        push_ticks(&mut inbox, 100..=102);
        let taken = inbox.take_all();
        let views = snapshots(&taken);
        let last = views.last().expect("a snapshot");
        assert_eq!(last.tick, Tick::new(102));
        let ticks: Vec<u32> = last
            .skipped_ticks
            .iter()
            .map(|tick| tick.tick.index())
            .collect();
        assert!(
            ticks.windows(2).all(|pair| pair[0] < pair[1]),
            "skipped ticks are strictly increasing: {ticks:?}"
        );
        assert!(ticks.contains(&100) && ticks.contains(&101));
        assert!(ticks.iter().all(|tick| *tick < 102));
    }

    #[test]
    fn a_tick_folded_from_before_other_messages_leaves_them_in_their_order() {
        let mut inbox = Inbox::default();
        let last = u32::try_from(FOLD_FROM).expect("small");
        push_ticks(&mut inbox, 1..=last);
        for id in [1, 2] {
            inbox.push(ServerMsg::Echo { id }).expect("room");
        }
        push_ticks(&mut inbox, last + 1..=last + 1);

        let taken = inbox.take_all();
        let (older, newer) = taken.split_at(FOLD_FROM - 1);
        let older = snapshots(older);
        assert_eq!(older.len(), FOLD_FROM - 1);
        assert_eq!(older.last().unwrap().tick, Tick::new(last - 1));
        assert_eq!(
            newer[..2],
            [ServerMsg::Echo { id: 1 }, ServerMsg::Echo { id: 2 }]
        );
        let newest = snapshots(newer)[0];
        assert_eq!(newest.tick, Tick::new(last + 1));
        assert_eq!(newest.skipped_ticks.len(), 1);
        assert_eq!(newest.skipped_ticks[0].tick, Tick::new(last));
    }

    #[test]
    fn the_first_snapshot_is_never_folded_away() {
        let mut inbox = Inbox::default();
        push_ticks(&mut inbox, 1..=500);
        let taken = inbox.take_all();
        assert_eq!(
            snapshots(&taken).first().map(|view| view.tick),
            Some(Tick::new(1)),
            "the state the app starts from stays"
        );
    }

    #[test]
    fn messages_that_cannot_be_folded_overflow_at_their_cap() {
        let mut inbox = Inbox::default();
        let mut result = Ok(());
        for _ in 0..=MAX_INBOX {
            result = inbox.push(ServerMsg::Ping);
            if result.is_err() {
                break;
            }
        }
        assert_eq!(
            result,
            Err(InboxOverflow),
            "a flood of anything but ticks closes"
        );
    }

    #[test]
    fn a_page_hidden_for_many_times_the_skipped_tick_bound_keeps_the_link_and_a_true_count() {
        for multiple in [1, 2, 5, 20] {
            let mut inbox = Inbox::default();
            let ticks = u32::try_from(MAX_SKIPPED_TICKS).expect("small") * multiple + 70;
            for tick in 1..=ticks {
                inbox.push(tick_msg(tick, 3)).expect("the link stays open");
            }
            let held = inbox.held();
            assert_eq!(
                held,
                inbox.core.entries.iter().map(Entry::size).sum::<usize>(),
                "{multiple} times the bound: the count is what the entries are"
            );
            let last = inbox
                .core
                .entries
                .iter()
                .rev()
                .find_map(|entry| {
                    tick_view_ref(&entry.message).map(|(view, _)| (view, entry.carried))
                })
                .expect("a snapshot");
            assert_eq!(
                last.0.tick,
                Tick::new(ticks),
                "{multiple} times the bound: the latest state"
            );
            assert!(last.0.skipped_ticks.len() <= MAX_SKIPPED_TICKS);
            assert_eq!(
                last.1,
                last.0.skipped_ticks.iter().map(skipped_cost).sum::<usize>(),
                "{multiple} times the bound: the events carried are counted as the ones that are there"
            );
            inbox.take_all();
        }
    }

    #[test]
    fn heavy_events_are_let_go_oldest_first_at_the_byte_cap_and_never_close_the_link() {
        let per_tick = 2_000;
        let mut inbox = Inbox::default();
        let cost = per_tick * std::mem::size_of::<EventKind>();
        let ticks = u32::try_from(MAX_INBOX_BYTES / cost * 4).expect("small");
        for tick in 1..=ticks {
            inbox
                .push(tick_msg(tick, per_tick))
                .expect("the link stays open");
            assert!(
                inbox.held() <= MAX_INBOX_BYTES,
                "held {} at tick {tick}",
                inbox.held()
            );
        }
        let taken = inbox.take_all();
        let last = *snapshots(&taken).last().expect("a snapshot");
        assert_eq!(last.tick, Tick::new(ticks));
        let told = last.skipped_ticks.len();
        assert!(
            told > 0 && told < MAX_SKIPPED_TICKS,
            "{told} ticks of events kept"
        );
        assert_eq!(
            last.skipped_ticks.last().map(|skipped| skipped.tick),
            Some(Tick::new(ticks - 1)),
            "the newest kept, the oldest let go"
        );
    }

    #[test]
    fn a_snapshot_whose_tick_does_not_advance_is_held_as_it_came_and_panics_nothing() {
        for hostile in [1_u32, 70, 100] {
            let mut inbox = Inbox::default();
            push_ticks(&mut inbox, 1..=100);
            let before = inbox.len();
            inbox.push(snapshot(hostile)).expect("held, not a panic");
            let taken = inbox.take_all();
            assert_eq!(taken.len(), before + 1, "nothing is folded");
            let Some((view, _)) = taken.last().and_then(tick_view_ref) else {
                panic!("the snapshot is last")
            };
            assert_eq!(view.tick, Tick::new(hostile));
            assert!(
                view.skipped_ticks.is_empty(),
                "nothing is folded into {hostile}"
            );
        }
    }

    #[test]
    fn an_event_that_owns_heap_data_costs_more_than_one_that_does_not() {
        let plain = EventKind::ItemUsed {
            caster: None,
            item: ItemId::PHASE_BOOTS,
            at: None,
            target: None,
        };
        let award = GoldAward {
            recipient: SlotId::of::<0>(),
            team: Team::Radiant,
            kind: GoldAwardKind::KillBounty,
            amount: 100,
            gross: 100,
        };
        let died = EventKind::Died {
            unit: EntityId::new(1, 1),
            killer: None,
            denied: false,
            gold: 0,
            bounty: Some(100),
            assists: 0,
            awards: Some(Box::new(vec![award; 4])),
            credited_hero: Some(Box::new(EntityId::new(2, 1))),
            bounty_gross: None,
        };
        assert_eq!(event_cost(&plain), std::mem::size_of::<EventKind>());
        assert_eq!(
            event_cost(&died),
            std::mem::size_of::<EventKind>()
                + std::mem::size_of::<Vec<GoldAward>>()
                + 4 * std::mem::size_of::<GoldAward>()
                + std::mem::size_of::<EntityId>()
        );
    }

    #[test]
    fn wire_compact_events_cannot_amplify_held_decoded_memory_past_cap() {
        let mut inbox = Inbox::default();
        let per_batch = 4_096;
        let mut accepted = 0usize;
        let mut overflowed = false;
        for tick in 1..=u32::try_from(MAX_INBOX).expect("small") {
            match inbox.push(ServerMsg::Orders {
                tick: Tick::new(tick),
                orders: vec![
                    dotaoss_proto::SlotOrder::seat(
                        SlotId::of::<0>(),
                        dotaoss_proto::SeatOrder::Glyph,
                    );
                    per_batch
                ],
            }) {
                Ok(()) => accepted += 1,
                Err(InboxOverflow) => {
                    overflowed = true;
                    break;
                }
            }
        }
        assert!(overflowed, "compact message flood must hit the byte cap");
        let decoded_bytes = accepted * per_batch * std::mem::size_of::<dotaoss_proto::SlotOrder>();
        assert!(
            decoded_bytes <= MAX_INBOX_BYTES,
            "held decoded memory {decoded_bytes} exceeded cap {MAX_INBOX_BYTES}"
        );
    }

    #[test]
    fn snapshots_never_fold_events_across_a_viewer_switch() {
        let mut inbox = Inbox::default();
        for tick in 1..=u32::try_from(FOLD_FROM).expect("small") {
            let mut rec = dotaoss_proto::SideRecord::empty(Team::Radiant);
            rec.tick = Tick::new(tick);
            rec.view.tick = Tick::new(tick);
            rec.view.viewer = Some(Team::Radiant);
            rec.events.push(EventKind::ItemUsed {
                caster: None,
                item: ItemId::PHASE_BOOTS,
                at: None,
                target: None,
            });
            inbox
                .push(ServerMsg::Tick(Box::new(rec)))
                .expect("radiant tick");
        }
        let switch_tick = u32::try_from(FOLD_FROM).expect("small") + 1;
        let mut rec = dotaoss_proto::SideRecord::empty(Team::Dire);
        rec.tick = Tick::new(switch_tick);
        rec.view.tick = Tick::new(switch_tick);
        rec.view.viewer = Some(Team::Dire);
        rec.events.push(EventKind::ItemUsed {
            caster: None,
            item: ItemId::PHASE_BOOTS,
            at: None,
            target: None,
        });
        inbox
            .push(ServerMsg::Tick(Box::new(rec)))
            .expect("dire tick");

        let taken = inbox.take_all();
        let views = snapshots(&taken);
        let dire = views.last().expect("dire snapshot");
        assert_eq!(dire.tick, Tick::new(switch_tick));
        assert_eq!(dire.viewer, Some(Team::Dire));
        assert!(
            dire.skipped_ticks.is_empty(),
            "Radiant events must never fold into Dire's skipped_ticks across a viewer switch"
        );
    }

    #[test]
    fn pause_on_tick_with_events_never_emits_duplicate_skipped_tick() {
        let mut inbox = Inbox::default();
        for tick in 1..=70u32 {
            let mut rec = dotaoss_proto::SideRecord::empty(Team::Radiant);
            rec.tick = Tick::new(tick);
            rec.view.tick = Tick::new(tick);
            rec.view.viewer = Some(Team::Radiant);
            rec.events.push(EventKind::ItemUsed {
                caster: None,
                item: ItemId::PHASE_BOOTS,
                at: None,
                target: None,
            });
            inbox.push(ServerMsg::Tick(Box::new(rec))).expect("tick");
        }
        let pause = dotaoss_proto::PauseView {
            paused_by: Some(SlotId::of::<0>()),
            resume_countdown: dotaoss_proto::Ticks::ZERO,
            unpause_lock: dotaoss_proto::Ticks::new(30),
        };
        let mut paused = dotaoss_proto::SideRecord::empty(Team::Radiant);
        paused.tick = Tick::new(70);
        paused.view.tick = Tick::new(70);
        paused.view.viewer = Some(Team::Radiant);
        paused.view.pause = Some(pause);
        inbox
            .push(ServerMsg::Tick(Box::new(paused)))
            .expect("pause frame");

        let mut next = dotaoss_proto::SideRecord::empty(Team::Radiant);
        next.tick = Tick::new(71);
        next.view.tick = Tick::new(71);
        next.view.viewer = Some(Team::Radiant);
        next.events.push(EventKind::ItemUsed {
            caster: None,
            item: ItemId::PHASE_BOOTS,
            at: None,
            target: None,
        });
        inbox
            .push(ServerMsg::Tick(Box::new(next)))
            .expect("tick 71");

        let taken = inbox.take_all();
        let views = snapshots(&taken);
        let mut prev_tick = None;
        for view in &views {
            for skipped in &view.skipped_ticks {
                if let Some(prev) = prev_tick {
                    assert!(
                        skipped.tick > prev,
                        "skipped tick {:?} must follow previous delivered tick {:?}",
                        skipped.tick,
                        prev
                    );
                }
                assert!(
                    skipped.tick < view.tick,
                    "skipped tick {:?} must precede view tick {:?}",
                    skipped.tick,
                    view.tick
                );
            }
            prev_tick = Some(view.tick);
        }
        assert_eq!(views.last().expect("last").tick, Tick::new(71));
    }

    #[test]
    fn pause_replacing_eventless_tick_and_post_drain_pause_keep_skipped_ticks_exact() {
        // Case A: tick 70 has no events, is replaced by two pause updates, then tick 71 folds it.
        let mut inbox = Inbox::default();
        for tick in 1..=69u32 {
            inbox.push(tick_msg(tick, 1)).expect("tick");
        }
        inbox.push(tick_msg(70, 0)).expect("eventless tick 70");
        for lock in [30, 15] {
            let paused = dotaoss_proto::FullRecord::new(
                Tick::new(70),
                WorldView {
                    tick: Tick::new(70),
                    pause: Some(dotaoss_proto::PauseView {
                        paused_by: Some(SlotId::of::<0>()),
                        resume_countdown: dotaoss_proto::Ticks::ZERO,
                        unpause_lock: dotaoss_proto::Ticks::new(lock),
                    }),
                    ..WorldView::default()
                },
                Vec::new(),
            );
            inbox
                .push(ServerMsg::Spectate(Box::new(paused)))
                .expect("pause");
        }
        inbox.push(tick_msg(71, 1)).expect("tick 71");
        let taken = inbox.take_all();
        let views = snapshots(&taken);
        let last = views.last().expect("tick 71");
        assert_eq!(last.tick, Tick::new(71));
        assert_eq!(
            last.skipped_ticks.last().map(|s| s.tick),
            Some(Tick::new(70)),
            "replaced sole entry for tick 70 must stay in skipped_ticks when tick 71 folds it"
        );

        // Case B: after take_all() delivered tick 71, non-tick traffic fills the inbox, a pause
        // update for tick 71 arrives, then tick 72 folds it without emitting SkippedTick(71).
        for _ in 0..FOLD_FROM {
            inbox.push(ServerMsg::Ping).expect("ping");
        }
        let paused = dotaoss_proto::FullRecord::new(
            Tick::new(71),
            WorldView {
                tick: Tick::new(71),
                pause: Some(dotaoss_proto::PauseView {
                    paused_by: Some(SlotId::of::<0>()),
                    resume_countdown: dotaoss_proto::Ticks::ZERO,
                    unpause_lock: dotaoss_proto::Ticks::new(30),
                }),
                ..WorldView::default()
            },
            Vec::new(),
        );
        inbox
            .push(ServerMsg::Spectate(Box::new(paused)))
            .expect("pause 71");
        inbox.push(tick_msg(72, 1)).expect("tick 72");
        let taken2 = inbox.take_all();
        let views2 = snapshots(&taken2);
        let last2 = views2.last().expect("tick 72");
        assert_eq!(last2.tick, Tick::new(72));
        assert!(
            last2.skipped_ticks.is_empty(),
            "pause repeat of already-delivered tick 71 must not become a SkippedTick on tick 72"
        );
    }
}
