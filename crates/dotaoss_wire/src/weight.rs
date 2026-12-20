//! Decoded heap weight accounting shared by browser [`Inbox`](crate::Inbox) and native socket
//! [`Net`](crate::Net) inboxes.

use std::mem::size_of;

use dotaoss_proto::{
    AbilityId, AbilityView, AggroView, Body, DraftAbilitySlot, DraftHeroSlot, EffectView, EntityId,
    EventKind, GlyphView, GoldAward, GroundZoneView, HeroId, ItemId, ItemView, LairView, LobbySlot,
    LootView, MatchInfo, MatchLeave, MatchStats, NeutralEnchantmentView, Order, OrderDelayView,
    Pick, PlantedTreeView, PlayerView, PoolView, ProjectileView, RadarView, RelocateWarning,
    RuneView, ScanView, SeatDraftState, ServerMsg, ShopEntry, ShopZoneView, SkippedTick, SlotOrder,
    SlotStats, StockView, TalentView, TeleportView, TetherSpan, TetherView, UnitView, Vec2,
    WorldView, payload_len,
};

/// What a skipped tick is counted as besides its events.
pub(crate) const SKIPPED_TICK_COST: usize = 32;

/// What a held message is counted as: the larger of its wire length and decoded heap weight.
pub fn message_weight(message: &ServerMsg) -> usize {
    let wire = payload_len(message).unwrap_or(dotaoss_proto::MAX_PAYLOAD_LEN);
    wire.max(decoded_weight(message))
}

/// What a skipped tick's events are counted as: what they take decoded, not what they were on the
/// wire.
pub(crate) fn skipped_cost(skipped: &SkippedTick) -> usize {
    SKIPPED_TICK_COST + skipped.events.iter().map(event_cost).sum::<usize>()
}

/// What one event takes: itself and the heap data of the few variants that own some (a death's gold
/// awards and credited hero; the rest are plain values).
pub(crate) fn event_cost(event: &EventKind) -> usize {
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
        _ => 0,
    };
    size_of::<EventKind>() + heap
}

fn decoded_weight(message: &ServerMsg) -> usize {
    let heap = match message {
        ServerMsg::Tick(record) => {
            snapshot_weight(&record.view)
                + record.events.iter().map(event_cost).sum::<usize>()
                + record.orders.len() * size_of::<SlotOrder>()
        }
        ServerMsg::Spectate(record) => {
            snapshot_weight(&record.view) + record.events.iter().map(event_cost).sum::<usize>()
        }
        ServerMsg::Orders { orders, .. } => orders.len() * size_of::<SlotOrder>(),
        ServerMsg::Scenery { trees, .. } => trees.len() * size_of::<Vec2>(),
        ServerMsg::LobbyState {
            slots,
            heroes,
            pick,
            ..
        } => {
            let phase_heap = match pick.as_ref() {
                dotaoss_proto::PickPhase::CaptainsMode(cm) => {
                    (cm.bans.len() + cm.radiant_picks.len() + cm.dire_picks.len())
                        * size_of::<HeroId>()
                }
                dotaoss_proto::PickPhase::AbilityDraft(ad) => {
                    ad.pool.heroes.len() * size_of::<DraftHeroSlot>()
                        + ad.pool.abilities.len() * size_of::<DraftAbilitySlot>()
                        + ad.seats
                            .iter()
                            .map(|s| {
                                size_of::<SeatDraftState>()
                                    + s.basics.len() * size_of::<AbilityId>()
                            })
                            .sum::<usize>()
                }
                _ => 0,
            };
            slots
                .iter()
                .map(|slot| size_of::<LobbySlot>() + slot.name.len())
                .sum::<usize>()
                + heroes.len() * size_of::<HeroId>()
                + phase_heap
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
    let shop: usize = info.shop.iter().map(shop_entry_weight).sum();
    let secret_shops: usize = info.secret_shops.iter().map(shop_zone_weight).sum();
    size_of::<MatchInfo>()
        + info.trees.len() * size_of::<Vec2>()
        + info.terrain_rle.len() * size_of::<(u16, u8)>()
        + info.opaque_cells.len() * size_of::<(u16, u16)>()
        + info.picks.len() * size_of::<Pick>()
        + shop
        + secret_shops
}

fn shop_entry_weight(entry: &ShopEntry) -> usize {
    let alternatives: usize = entry
        .alternatives
        .iter()
        .map(|recipe| size_of::<Vec<ItemId>>() + recipe.len() * size_of::<ItemId>())
        .sum();
    size_of::<ShopEntry>() + entry.components.len() * size_of::<ItemId>() + alternatives
}

fn shop_zone_weight(zone: &ShopZoneView) -> usize {
    size_of::<ShopZoneView>() + zone.corners.len() * size_of::<Vec2>()
}

fn match_stats_weight(stats: &MatchStats) -> usize {
    stats.slots.len() * size_of::<SlotStats>() + stats.leaves.len() * size_of::<MatchLeave>()
}

fn snapshot_weight(view: &WorldView) -> usize {
    let units: usize = view.units.iter().map(unit_weight).sum();
    let players: usize = view.players.iter().map(player_weight).sum();
    let skipped: usize = view.skipped_ticks.iter().map(skipped_cost).sum();
    let tethers: usize = view
        .tethers
        .iter()
        .map(|tether| size_of::<TetherView>() + tether.spans.len() * size_of::<TetherSpan>())
        .sum();
    let scans: usize = view
        .scans
        .iter()
        .map(|scan| size_of::<ScanView>() + scan.radars.len() * size_of::<RadarView>())
        .sum();
    units
        + players
        + skipped
        + tethers
        + scans
        + view.projectiles.len() * size_of::<ProjectileView>()
        + view.felled_trees.len() * size_of::<u32>()
        + view.planted_trees.len() * size_of::<Vec2>()
        + view.planted_tree_states.len() * size_of::<PlantedTreeView>()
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
        + view.relocate_warnings.len() * size_of::<RelocateWarning>()
        + view.ground_zones.len() * size_of::<GroundZoneView>()
}

fn unit_weight(unit: &UnitView) -> usize {
    size_of::<UnitView>()
        + unit.abilities.len() * size_of::<AbilityView>()
        + unit.items.len() * size_of::<Option<ItemView>>()
        + unit.effects.len() * size_of::<EffectView>()
        + unit.queue.len() * size_of::<Order>()
}

fn player_weight(player: &PlayerView) -> usize {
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
        + player.neutral_offer.as_ref().map_or(0, |offer| {
            offer.artifacts.len() * size_of::<ItemId>()
                + offer.enchantments.len() * size_of::<NeutralEnchantmentView>()
        })
}
