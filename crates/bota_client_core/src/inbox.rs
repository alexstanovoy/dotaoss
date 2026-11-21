//! The messages a browser link holds for the app between two frames.
//!
//! A browser socket cannot be told to stop reading, and a page that is hidden or minimised draws no
//! frames, so nothing drains the inbox for as long as it stays so. Closing the link at some size
//! would lose the match of whoever switched tabs for a minute. Instead the inbox does what the
//! server does for a slow reader: a tick that a newer one overtakes before the app took it is folded
//! into the newer snapshot's [`WorldView::skipped_ticks`], so states are skipped and no event is.
//! What is held stays bounded: one snapshot, at most [`MAX_SKIPPED_TICKS`] ticks' events, and the
//! messages that cannot be folded, which have their caps.

use std::collections::VecDeque;

use bota_proto::{MAX_SKIPPED_TICKS, ServerMsg, SkippedTick, WorldView, payload_len};

/// Messages held for the app at most; past them the link closes.
const MAX_INBOX: usize = 1024;
/// Message bytes held for the app at most, past which the link closes as well: a decoded message
/// takes up to some sixteen times its bytes.
const MAX_INBOX_BYTES: usize = 16 * 1024 * 1024;
/// Messages held from which a new snapshot takes the previous one in. A page that draws every
/// frame never holds this many, so its ticks arrive whole as they were sent.
const FOLD_FROM: usize = 64;

/// The inbox is past its caps with messages that cannot be folded.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Overflow;

/// One message held, with its payload bytes and the bytes of the folded ticks' events it carries.
struct Entry {
    message: ServerMsg,
    own: usize,
    carried: usize,
}

impl Entry {
    fn size(&self) -> usize {
        self.own + self.carried
    }
}

/// What the app has not taken yet, in the order it came.
#[derive(Default)]
pub(crate) struct Inbox {
    entries: VecDeque<Entry>,
    held: usize,
    /// The first snapshot is the state the app starts from and is never folded away, as the server
    /// keeps the first tick it queues.
    first_tick: Option<u32>,
    /// Messages ever held, so that a caller can tell whether one came in.
    received: u64,
}

impl Inbox {
    pub(crate) fn received(&self) -> u64 {
        self.received
    }

    /// Holds `message`; a snapshot first takes in the one before it when the inbox has filled up.
    pub(crate) fn push(&mut self, message: ServerMsg) -> Result<(), Overflow> {
        let own = payload_len(&message).unwrap_or(bota_proto::MAX_PAYLOAD_LEN);
        let mut entry = Entry {
            message,
            own,
            carried: 0,
        };
        if let ServerMsg::Snapshot { view } = &mut entry.message {
            self.first_tick.get_or_insert(view.tick);
            if self.is_filling() {
                entry.carried = self.fold_previous_into(view);
            }
        }
        if self.entries.len() >= MAX_INBOX || self.held + entry.size() > MAX_INBOX_BYTES {
            return Err(Overflow);
        }
        self.held += entry.size();
        self.received += 1;
        self.entries.push_back(entry);
        Ok(())
    }

    /// Everything held, oldest first.
    pub(crate) fn take_all(&mut self) -> Vec<ServerMsg> {
        self.held = 0;
        self.entries.drain(..).map(|entry| entry.message).collect()
    }

    #[cfg(test)]
    fn len(&self) -> usize {
        self.entries.len()
    }

    fn is_filling(&self) -> bool {
        self.entries.len() >= FOLD_FROM || self.held >= MAX_INBOX_BYTES / 2
    }

    /// Takes the latest held snapshot and its events out and puts them in `newer`'s skipped ticks;
    /// returns the bytes of the events `newer` carries then. Nothing happens, and 0 is returned,
    /// when there is no such pair.
    fn fold_previous_into(&mut self, newer: &mut WorldView) -> usize {
        let Some(at) = self.entries.iter().rposition(|entry| {
            matches!(&entry.message, ServerMsg::Snapshot { view } if Some(view.tick) != self.first_tick)
        }) else {
            return 0;
        };
        let ServerMsg::Snapshot { view: older } = &self.entries[at].message else {
            unreachable!("the position holds a snapshot");
        };
        let tick = older.tick;
        // The events of a tick come after its snapshot; without them the tick is not complete.
        let Some(events_at) = self.entries.iter().skip(at + 1).position(|entry| {
            matches!(&entry.message, ServerMsg::Events { tick: events, .. } if *events == tick)
        }) else {
            return 0;
        };
        let events_at = at + 1 + events_at;
        let (Some(events), Some(older)) = (self.entries.remove(events_at), self.entries.remove(at))
        else {
            unreachable!("both positions were just found");
        };
        self.held -= events.size() + older.size();
        let carried = older.carried + events.own;
        let (ServerMsg::Events { events, .. }, ServerMsg::Snapshot { view: older }) =
            (events.message, older.message)
        else {
            unreachable!("the positions hold an events batch and a snapshot");
        };
        assert!(older.tick < newer.tick, "ticks arrive in order");
        let mut skipped = older.skipped_ticks;
        skipped.push(SkippedTick {
            tick: older.tick,
            events,
        });
        // Past the bound the oldest ticks' events are let go: as for a seat that comes back after
        // a lost link, which is told the state and not what it missed.
        let excess = skipped.len().saturating_sub(MAX_SKIPPED_TICKS);
        skipped.drain(..excess);
        newer.skipped_ticks = skipped;
        carried
    }
}

#[cfg(test)]
mod tests {
    use bota_proto::{EventKind, ItemId};

    use super::*;

    fn snapshot(tick: u32) -> ServerMsg {
        ServerMsg::Snapshot {
            view: WorldView {
                tick,
                viewer: None,
                units: Vec::new(),
                projectiles: Vec::new(),
                players: Vec::new(),
                felled_trees: Vec::new(),
                planted_trees: Vec::new(),
                loot: Vec::new(),
                aggro: Vec::new(),
                order_delays: Vec::new(),
                skipped_ticks: Vec::new(),
                stock: Vec::new(),
                talents: Vec::new(),
                teleports: Vec::new(),
                glyphs: Vec::new(),
                clock: None,
                runes: Vec::new(),
                pools: Vec::new(),
                tethers: Vec::new(),
                lairs: Vec::new(),
            },
        }
    }

    fn events(tick: u32) -> ServerMsg {
        ServerMsg::Events {
            tick,
            events: vec![EventKind::ItemUsed {
                caster: None,
                item: ItemId::PHASE_BOOTS,
                at: None,
                target: None,
            }],
        }
    }

    /// The server's order: a tick's snapshot, then its events.
    fn push_ticks(inbox: &mut Inbox, ticks: std::ops::RangeInclusive<u32>) {
        for tick in ticks {
            inbox.push(snapshot(tick)).expect("room");
            inbox.push(events(tick)).expect("room");
        }
    }

    fn snapshots(taken: &[ServerMsg]) -> Vec<&WorldView> {
        taken
            .iter()
            .filter_map(|message| match message {
                ServerMsg::Snapshot { view } => Some(view),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn a_page_that_keeps_up_gets_every_tick_whole() {
        let mut inbox = Inbox::default();
        push_ticks(&mut inbox, 1..=10);
        assert_eq!(inbox.received(), 20, "every message is counted as it comes");
        let taken = inbox.take_all();
        assert_eq!(taken.len(), 20, "ten snapshots and ten event batches");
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
        // Ten times more messages than the inbox could hold, and the app took none.
        let ticks = u32::try_from(MAX_INBOX).expect("a small cap") * 5;
        for tick in 1..=ticks {
            inbox.push(snapshot(tick)).expect("the link stays open");
            inbox.push(events(tick)).expect("the link stays open");
        }
        assert_eq!(inbox.len(), FOLD_FROM, "what is held stays bounded");
        let taken = inbox.take_all();
        let views = snapshots(&taken);
        let last = views.last().expect("a snapshot");
        assert_eq!(last.tick, ticks, "the latest state is there");
        let skipped: Vec<u32> = last.skipped_ticks.iter().map(|tick| tick.tick).collect();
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
        assert_eq!(last.tick, 102);
        let ticks: Vec<u32> = last.skipped_ticks.iter().map(|tick| tick.tick).collect();
        assert!(
            ticks.windows(2).all(|pair| pair[0] < pair[1]),
            "skipped ticks are strictly increasing: {ticks:?}"
        );
        assert!(ticks.contains(&100) && ticks.contains(&101));
        assert!(ticks.iter().all(|tick| *tick < 102));
    }

    #[test]
    fn the_first_snapshot_is_never_folded_away() {
        let mut inbox = Inbox::default();
        push_ticks(&mut inbox, 1..=500);
        let taken = inbox.take_all();
        assert_eq!(
            snapshots(&taken).first().map(|view| view.tick),
            Some(1),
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
            Err(Overflow),
            "a flood of anything but ticks closes"
        );
    }
}
