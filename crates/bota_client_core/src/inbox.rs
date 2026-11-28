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
//! long it was and the bound ([`crate::LinkEnd::WindowAway`]).
//!
//! What is held stays bounded by messages and by bytes, counted as it is held; the messages that
//! cannot be folded have the caps.

use std::collections::VecDeque;

use bota_proto::{
    AbilityView, AggroView, Body, EffectView, EntityId, EventKind, GlyphView, GoldAward,
    GroundZoneView, HeroId, ItemId, ItemView, LairView, LobbySlot, LootView, MAX_SKIPPED_TICKS,
    MatchInfo, MatchLeave, MatchStats, NeutralCraftingView, NeutralEnchantmentView, Order,
    OrderDelayView, Pick, PlayerView, PoolView, ProjectileView, RadarView, RelocateWarning,
    RuneView, ServerMsg, ShopEntry, SkippedTick, SlotOrder, SlotStats, StockView, TalentView,
    TeleportView, TetherView, UnitView, Vec2, WorldView, payload_len,
};

/// Messages held for the app at most; past them the link closes.
const MAX_INBOX: usize = 1024;
/// Bytes held for the app at most, counted by the larger of wire payload length and decoded heap
/// weight, past which the link closes as well.
const MAX_INBOX_BYTES: usize = 16 * 1024 * 1024;
/// Messages held from which a new snapshot takes the previous one in. A page that draws every
/// frame never holds this many, so its ticks arrive whole as they were sent.
const FOLD_FROM: usize = 64;
/// What a skipped tick is counted as besides its events.
const SKIPPED_TICK_COST: usize = 32;

/// The inbox is past its caps with messages that cannot be folded.
#[derive(Debug, PartialEq, Eq)]
pub struct InboxOverflow;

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
pub struct Inbox {
    entries: VecDeque<Entry>,
    held: usize,
    /// The first snapshot is the state the app starts from and is never folded away, as the server
    /// keeps the first tick it queues.
    first_tick: Option<u32>,
    /// Messages ever held, so that a caller can tell whether one came in.
    received: u64,
}

impl Inbox {
    /// Number of messages accepted so far, including messages since drained or folded.
    pub fn received(&self) -> u64 {
        self.received
    }

    /// Holds `message`; a snapshot first takes in the one before it when the inbox has filled up.
    pub fn push(&mut self, message: ServerMsg) -> Result<(), InboxOverflow> {
        let own = message_weight(&message);
        let mut entry = Entry {
            message,
            own,
            carried: 0,
        };
        if let ServerMsg::Snapshot { view } = &mut entry.message {
            self.first_tick.get_or_insert(view.tick);
            if self.is_filling() {
                entry.carried = self.fold_previous_into(view, own);
            }
        }
        let size = entry.size();
        if self.entries.len() < MAX_INBOX
            && size <= MAX_INBOX_BYTES
            && self.held + size > MAX_INBOX_BYTES
        {
            self.shed_skipped(self.held + size - MAX_INBOX_BYTES);
        }
        if self.entries.len() >= MAX_INBOX || self.held + size > MAX_INBOX_BYTES {
            return Err(InboxOverflow);
        }
        self.held += size;
        self.received += 1;
        self.entries.push_back(entry);
        Ok(())
    }

    /// Everything held, oldest first.
    pub fn take_all(&mut self) -> Vec<ServerMsg> {
        self.held = 0;
        self.entries.drain(..).map(|entry| entry.message).collect()
    }

    #[cfg(test)]
    fn len(&self) -> usize {
        self.entries.len()
    }

    #[cfg(test)]
    fn held(&self) -> usize {
        self.held
    }

    fn is_filling(&self) -> bool {
        self.entries.len() >= FOLD_FROM || self.held >= MAX_INBOX_BYTES / 2
    }

    /// Takes the latest held snapshot and its events out and puts them in `newer`'s skipped ticks,
    /// before the ones `newer` came with; returns the bytes the ticks put there are counted as. Nothing
    /// happens, and 0 is returned, when there is no such pair, or when `newer` is not later than the
    /// snapshot (a server that breaks the order is the session's to refuse, with its reason, not a
    /// reason to fail here). `own` is what `newer` is counted as without them.
    fn fold_previous_into(&mut self, newer: &mut WorldView, own: usize) -> usize {
        let Some(at) = self.entries.iter().rposition(|entry| {
            matches!(&entry.message, ServerMsg::Snapshot { view } if Some(view.tick) != self.first_tick)
        }) else {
            return 0;
        };
        let tick = match &self.entries[at].message {
            ServerMsg::Snapshot { view } if view.tick < newer.tick => view.tick,
            _ => return 0,
        };
        // The events of a tick come after its snapshot; without them the tick is not complete.
        let Some(events_at) = self.entries.iter().skip(at + 1).position(|entry| {
            matches!(&entry.message, ServerMsg::Events { tick: events, .. } if *events == tick)
        }) else {
            return 0;
        };
        let events_at = at + 1 + events_at;
        let (Some(events), Some(older)) = (self.entries.remove(events_at), self.entries.remove(at))
        else {
            return 0;
        };
        let released = events.size() + older.size();
        debug_assert!(
            self.held >= released,
            "the inbox counts {} bytes held and takes out {released}",
            self.held
        );
        self.held = self.held.saturating_sub(released);
        let (ServerMsg::Events { events, .. }, ServerMsg::Snapshot { view: older }) =
            (events.message, older.message)
        else {
            return 0;
        };
        let mut folded = older.skipped_ticks;
        folded.push(SkippedTick {
            tick: older.tick,
            events,
        });
        let arrived = std::mem::take(&mut newer.skipped_ticks);
        // What is held stays under both bounds: past them the oldest ticks' events are let go, as the
        // protocol itself lets go of those more than MAX_SKIPPED_TICKS back (a seat that comes back
        // after a lost link is told the state and not what it missed). What is let go is no longer counted.
        let mut cost: usize = folded.iter().map(skipped_cost).sum();
        let mut dropped = 0;
        while dropped < folded.len()
            && (folded.len() - dropped + arrived.len() > MAX_SKIPPED_TICKS
                || self.held + own + cost > MAX_INBOX_BYTES)
        {
            cost -= skipped_cost(&folded[dropped]);
            dropped += 1;
        }
        folded.drain(..dropped);
        folded.extend(arrived);
        newer.skipped_ticks = folded;
        cost
    }

    /// Drops the oldest folded ticks' events from held snapshots to free at least `needed` bytes.
    fn shed_skipped(&mut self, mut needed: usize) {
        for entry in &mut self.entries {
            if needed == 0 {
                break;
            }
            if entry.carried == 0 {
                continue;
            }
            let ServerMsg::Snapshot { view } = &mut entry.message else {
                continue;
            };
            let mut dropped = 0;
            let mut freed = 0;
            while dropped < view.skipped_ticks.len() && freed < needed {
                let cost = skipped_cost(&view.skipped_ticks[dropped]);
                if cost > entry.carried - freed {
                    break;
                }
                freed += cost;
                dropped += 1;
            }
            if dropped > 0 {
                view.skipped_ticks.drain(..dropped);
                entry.carried -= freed;
                self.held = self.held.saturating_sub(freed);
                needed = needed.saturating_sub(freed);
            }
        }
    }
}

/// What a held message is counted as: the larger of its wire length and decoded heap weight.
fn message_weight(message: &ServerMsg) -> usize {
    let wire = payload_len(message).unwrap_or(bota_proto::MAX_PAYLOAD_LEN);
    wire.max(decoded_weight(message))
}

fn decoded_weight(message: &ServerMsg) -> usize {
    use std::mem::size_of;
    let heap = match message {
        ServerMsg::Events { events, .. } => events.iter().map(event_cost).sum(),
        ServerMsg::Snapshot { view } => snapshot_weight(view),
        ServerMsg::Orders { orders, .. } => orders.len() * size_of::<SlotOrder>(),
        ServerMsg::Scenery { trees, .. } => trees.len() * size_of::<Vec2>(),
        ServerMsg::LobbyState { slots, heroes, .. } => {
            slots
                .iter()
                .map(|slot| size_of::<LobbySlot>() + slot.name.len())
                .sum::<usize>()
                + heroes.len() * size_of::<HeroId>()
        }
        ServerMsg::MatchStart { info } => match_info_weight(info),
        ServerMsg::MatchOver { stats, .. } => match_stats_weight(stats),
        ServerMsg::MatchAborted { stats, .. } => stats.as_ref().map_or(0, match_stats_weight),
        ServerMsg::Compressed(bytes) => bytes.len(),
        ServerMsg::SeatIdentity(id) => id.name.len() + id.version.as_ref().map_or(0, String::len),
        ServerMsg::Heard(heard) => match &heard.line.body {
            Body::Text(text) => text.len(),
            _ => 0,
        },
        _ => 0,
    };
    size_of::<ServerMsg>() + heap
}

fn match_info_weight(info: &MatchInfo) -> usize {
    use std::mem::size_of;
    size_of::<MatchInfo>()
        + info.trees.len() * size_of::<Vec2>()
        + info.terrain_rle.len() * size_of::<(u16, u8)>()
        + info.opaque_cells.len() * size_of::<(u16, u16)>()
        + info.picks.len() * size_of::<Pick>()
        + info.shop.len() * size_of::<ShopEntry>()
}

fn match_stats_weight(stats: &MatchStats) -> usize {
    use std::mem::size_of;
    stats.slots.len() * size_of::<SlotStats>() + stats.leaves.len() * size_of::<MatchLeave>()
}

fn snapshot_weight(view: &WorldView) -> usize {
    use std::mem::size_of;
    let units: usize = view.units.iter().map(unit_weight).sum();
    let players: usize = view.players.iter().map(player_weight).sum();
    let skipped: usize = view.skipped_ticks.iter().map(skipped_cost).sum();
    units
        + players
        + skipped
        + view.projectiles.len() * size_of::<ProjectileView>()
        + view.felled_trees.len() * size_of::<u32>()
        + view.planted_trees.len() * size_of::<Vec2>()
        + view.loot.len() * size_of::<LootView>()
        + view.aggro.len() * size_of::<AggroView>()
        + view.order_delays.len() * size_of::<OrderDelayView>()
        + view.stock.len() * size_of::<StockView>()
        + view.talents.len() * size_of::<TalentView>()
        + view.teleports.len() * size_of::<TeleportView>()
        + view.glyphs.len() * size_of::<GlyphView>()
        + view.runes.len() * size_of::<RuneView>()
        + view.pools.len() * size_of::<PoolView>()
        + view.lairs.len() * size_of::<LairView>()
        + view.tethers.len() * size_of::<TetherView>()
        + view.relocate_warnings.len() * size_of::<RelocateWarning>()
        + view.ground_zones.len() * size_of::<GroundZoneView>()
}

fn unit_weight(unit: &UnitView) -> usize {
    use std::mem::size_of;
    size_of::<UnitView>()
        + unit.abilities.len() * size_of::<AbilityView>()
        + unit.items.len() * size_of::<Option<ItemView>>()
        + unit.effects.len() * size_of::<EffectView>()
        + unit.queue.len() * size_of::<Order>()
}

fn player_weight(player: &PlayerView) -> usize {
    use std::mem::size_of;
    size_of::<PlayerView>()
        + player
            .stash
            .as_ref()
            .map_or(0, |stash| stash.len() * size_of::<Option<ItemView>>())
        + player
            .courier_bag
            .as_ref()
            .map_or(0, |bag| bag.len() * size_of::<Option<ItemView>>())
        + player.kit.as_ref().map_or(0, |kit| {
            kit.abilities.len() * size_of::<AbilityView>()
                + kit.items.len() * size_of::<Option<ItemView>>()
        })
}

/// What a skipped tick's events are counted as: what they take decoded, not what they were on the wire.
fn skipped_cost(skipped: &SkippedTick) -> usize {
    SKIPPED_TICK_COST + skipped.events.iter().map(event_cost).sum::<usize>()
}

/// What one event takes: itself and the heap data of the few variants that own some (a death's gold
/// awards and credited hero, a scan's radars; the rest are plain values).
fn event_cost(event: &EventKind) -> usize {
    use std::mem::size_of;
    let heap = match event {
        EventKind::Died {
            awards,
            credited_hero,
            ..
        } => {
            awards.as_ref().map_or(0, |awards| {
                size_of::<Vec<GoldAward>>() + awards.len() * size_of::<GoldAward>()
            }) + credited_hero.as_ref().map_or(0, |_| size_of::<EntityId>())
        }
        EventKind::Scan { radars, .. } => radars.len() * size_of::<RadarView>(),
        EventKind::NeutralCrafting(view) => {
            size_of::<NeutralCraftingView>()
                + view.artifacts.len() * size_of::<ItemId>()
                + view.enchantments.len() * size_of::<NeutralEnchantmentView>()
        }
        _ => 0,
    };
    size_of::<EventKind>() + heap
}

#[cfg(test)]
mod tests {
    use bota_proto::ItemId;

    use super::*;

    fn snapshot(tick: u32) -> ServerMsg {
        ServerMsg::Snapshot {
            view: WorldView {
                tick,
                ..Default::default()
            },
        }
    }

    fn events(tick: u32) -> ServerMsg {
        events_of(tick, 1)
    }

    fn events_of(tick: u32, count: usize) -> ServerMsg {
        ServerMsg::Events {
            tick,
            events: vec![
                EventKind::ItemUsed {
                    caster: None,
                    item: ItemId::PHASE_BOOTS,
                    at: None,
                    target: None,
                };
                count
            ],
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
            Err(InboxOverflow),
            "a flood of anything but ticks closes"
        );
    }

    /// The bound a hidden tab holds to is the same however long it stays hidden: ticks and bytes are
    /// counted as they are held, so what is let go no longer counts and the link is never closed for it.
    #[test]
    fn a_page_hidden_for_many_times_the_skipped_tick_bound_keeps_the_link_and_a_true_count() {
        for multiple in [1, 2, 5, 20] {
            let mut inbox = Inbox::default();
            let ticks = u32::try_from(MAX_SKIPPED_TICKS).expect("small") * multiple + 70;
            for tick in 1..=ticks {
                inbox.push(snapshot(tick)).expect("the link stays open");
                inbox.push(events_of(tick, 3)).expect("the link stays open");
            }
            let held = inbox.held();
            assert_eq!(
                held,
                inbox.entries.iter().map(Entry::size).sum::<usize>(),
                "{multiple} times the bound: the count is what the entries are"
            );
            let last = inbox
                .entries
                .iter()
                .rev()
                .find_map(|entry| match &entry.message {
                    ServerMsg::Snapshot { view } => Some((view, entry.carried)),
                    _ => None,
                })
                .expect("a snapshot");
            assert_eq!(
                last.0.tick, ticks,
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

    /// Events are bytes as well: many of them per tick reach the byte cap long before the tick bound,
    /// and the oldest ticks' events are let go instead of the link closing, at every multiple of it.
    #[test]
    fn heavy_events_are_let_go_oldest_first_at_the_byte_cap_and_never_close_the_link() {
        let per_tick = 2_000;
        let mut inbox = Inbox::default();
        let cost = per_tick * std::mem::size_of::<EventKind>();
        // Enough ticks to pass the cap four times over, by the counted size.
        let ticks = u32::try_from(MAX_INBOX_BYTES / cost * 4).expect("small");
        for tick in 1..=ticks {
            inbox.push(snapshot(tick)).expect("the link stays open");
            inbox
                .push(events_of(tick, per_tick))
                .expect("the link stays open");
            assert!(
                inbox.held() <= MAX_INBOX_BYTES,
                "held {} at tick {tick}",
                inbox.held()
            );
        }
        let taken = inbox.take_all();
        let last = *snapshots(&taken).last().expect("a snapshot");
        assert_eq!(last.tick, ticks);
        let told = last.skipped_ticks.len();
        assert!(
            told > 0 && told < MAX_SKIPPED_TICKS,
            "{told} ticks of events kept"
        );
        assert_eq!(
            last.skipped_ticks.last().map(|skipped| skipped.tick),
            Some(ticks - 1),
            "the newest kept, the oldest let go"
        );
    }

    /// A server that sends a tick that is not later than the last must not take the client down: the
    /// inbox holds it as it came (the session refuses it with its reason) and folds nothing.
    #[test]
    fn a_snapshot_whose_tick_does_not_advance_is_held_as_it_came_and_panics_nothing() {
        for hostile in [1_u32, 70, 100] {
            let mut inbox = Inbox::default();
            push_ticks(&mut inbox, 1..=100);
            let before = inbox.len();
            inbox.push(snapshot(hostile)).expect("held, not a panic");
            let taken = inbox.take_all();
            assert_eq!(taken.len(), before + 1, "nothing is folded");
            let Some(ServerMsg::Snapshot { view }) = taken.last() else {
                panic!("the snapshot is last")
            };
            assert_eq!(view.tick, hostile);
            assert!(
                view.skipped_ticks.is_empty(),
                "nothing is folded into {hostile}"
            );
        }
    }

    /// The events that own heap data are counted with it: a scan's radars are more than the event itself.
    #[test]
    fn an_event_that_owns_heap_data_costs_more_than_one_that_does_not() {
        let plain = events_of(1, 1);
        let ServerMsg::Events { events: plain, .. } = plain else {
            panic!("events")
        };
        let scan = EventKind::Scan {
            team: bota_proto::Team::Radiant,
            charges: 1,
            next_charge_in: None,
            radars: vec![
                RadarView {
                    at: bota_proto::Vec2::ZERO,
                    ticks_left: 3,
                    found: false,
                };
                8
            ],
        };
        assert_eq!(event_cost(&plain[0]), std::mem::size_of::<EventKind>());
        assert_eq!(
            event_cost(&scan),
            std::mem::size_of::<EventKind>() + 8 * std::mem::size_of::<RadarView>()
        );
    }

    #[test]
    fn wire_compact_events_cannot_amplify_held_decoded_memory_past_cap() {
        let mut inbox = Inbox::default();
        let per_batch = 4_096;
        let mut accepted = 0usize;
        let mut overflowed = false;
        for tick in 1..=u32::try_from(MAX_INBOX).expect("small") {
            match inbox.push(events_of(tick, per_batch)) {
                Ok(()) => accepted += 1,
                Err(InboxOverflow) => {
                    overflowed = true;
                    break;
                }
            }
        }
        assert!(overflowed, "compact event flood must hit the byte cap");
        let decoded_bytes = accepted * per_batch * std::mem::size_of::<EventKind>();
        assert!(
            decoded_bytes <= MAX_INBOX_BYTES,
            "held decoded event memory {decoded_bytes} exceeded cap {MAX_INBOX_BYTES}"
        );
    }
}
