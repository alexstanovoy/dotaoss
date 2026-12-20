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

fn sum_sat(iter: impl Iterator<Item = usize>) -> usize {
    iter.fold(0usize, usize::saturating_add)
}

/// What a skipped tick's events are counted as: what they take decoded, not what they were on the
/// wire.
pub(crate) fn skipped_cost(skipped: &SkippedTick) -> usize {
    SKIPPED_TICK_COST.saturating_add(sum_sat(skipped.events.iter().map(event_cost)))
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
            let awards_bytes = awards.as_ref().map_or(0, |awards| {
                size_of::<Vec<GoldAward>>()
                    .saturating_add(awards.len().saturating_mul(size_of::<GoldAward>()))
            });
            let hero_bytes = credited_hero.as_ref().map_or(0, |_| size_of::<EntityId>());
            awards_bytes.saturating_add(hero_bytes)
        }
        _ => 0,
    };
    size_of::<EventKind>().saturating_add(heap)
}

fn decoded_weight(message: &ServerMsg) -> usize {
    let heap = match message {
        ServerMsg::Tick(record) => snapshot_weight(&record.view)
            .saturating_add(sum_sat(record.events.iter().map(event_cost)))
            .saturating_add(record.orders.len().saturating_mul(size_of::<SlotOrder>())),
        ServerMsg::Spectate(record) => snapshot_weight(&record.view)
            .saturating_add(sum_sat(record.events.iter().map(event_cost))),
        ServerMsg::Orders { orders, .. } => orders.len().saturating_mul(size_of::<SlotOrder>()),
        ServerMsg::Scenery { trees, .. } => trees.len().saturating_mul(size_of::<Vec2>()),
        ServerMsg::LobbyState {
            slots,
            heroes,
            pick,
            ..
        } => {
            let phase_heap = match pick.as_ref() {
                dotaoss_proto::PickPhase::CaptainsMode(cm) => cm
                    .bans
                    .len()
                    .saturating_add(cm.radiant_picks.len())
                    .saturating_add(cm.dire_picks.len())
                    .saturating_mul(size_of::<HeroId>()),
                dotaoss_proto::PickPhase::AbilityDraft(ad) => ad
                    .pool
                    .heroes
                    .len()
                    .saturating_mul(size_of::<DraftHeroSlot>())
                    .saturating_add(
                        ad.pool
                            .abilities
                            .len()
                            .saturating_mul(size_of::<DraftAbilitySlot>()),
                    )
                    .saturating_add(sum_sat(ad.seats.iter().map(|s| {
                        size_of::<SeatDraftState>()
                            .saturating_add(s.basics.len().saturating_mul(size_of::<AbilityId>()))
                    }))),
                _ => 0,
            };
            sum_sat(
                slots
                    .iter()
                    .map(|slot| size_of::<LobbySlot>().saturating_add(slot.name.len())),
            )
            .saturating_add(heroes.len().saturating_mul(size_of::<HeroId>()))
            .saturating_add(phase_heap)
        }
        ServerMsg::MatchStart { info } => match_info_weight(info),
        ServerMsg::MatchOver { stats, .. } => match_stats_weight(stats),
        ServerMsg::MatchAborted { stats, .. } => stats.as_ref().map_or(0, match_stats_weight),
        ServerMsg::Compressed(bytes) => bytes.len(),
        ServerMsg::SeatIdentity(id) => id
            .name
            .len()
            .saturating_add(id.version.as_ref().map_or(0, String::len)),
        ServerMsg::Heard(heard) => match &heard.line.body {
            Body::Text(text) => text.len(),
            _ => 0,
        },
        _ => 0,
    };
    size_of::<ServerMsg>().saturating_add(heap)
}

fn match_info_weight(info: &MatchInfo) -> usize {
    let shop = sum_sat(info.shop.iter().map(shop_entry_weight));
    let secret_shops = sum_sat(info.secret_shops.iter().map(shop_zone_weight));
    size_of::<MatchInfo>()
        .saturating_add(info.trees.len().saturating_mul(size_of::<Vec2>()))
        .saturating_add(
            info.terrain_rle
                .len()
                .saturating_mul(size_of::<(u16, u8)>()),
        )
        .saturating_add(
            info.opaque_cells
                .len()
                .saturating_mul(size_of::<(u16, u16)>()),
        )
        .saturating_add(info.picks.len().saturating_mul(size_of::<Pick>()))
        .saturating_add(shop)
        .saturating_add(secret_shops)
}

fn shop_entry_weight(entry: &ShopEntry) -> usize {
    let alternatives = sum_sat(entry.alternatives.iter().map(|recipe| {
        size_of::<Vec<ItemId>>().saturating_add(recipe.len().saturating_mul(size_of::<ItemId>()))
    }));
    size_of::<ShopEntry>()
        .saturating_add(entry.components.len().saturating_mul(size_of::<ItemId>()))
        .saturating_add(alternatives)
}

fn shop_zone_weight(zone: &ShopZoneView) -> usize {
    size_of::<ShopZoneView>().saturating_add(zone.corners.len().saturating_mul(size_of::<Vec2>()))
}

fn match_stats_weight(stats: &MatchStats) -> usize {
    stats
        .slots
        .len()
        .saturating_mul(size_of::<SlotStats>())
        .saturating_add(stats.leaves.len().saturating_mul(size_of::<MatchLeave>()))
}

fn snapshot_weight(view: &WorldView) -> usize {
    let units = sum_sat(view.units.iter().map(unit_weight));
    let players = sum_sat(view.players.iter().map(player_weight));
    let skipped = sum_sat(view.skipped_ticks.iter().map(skipped_cost));
    let tethers = sum_sat(view.tethers.iter().map(|tether| {
        size_of::<TetherView>()
            .saturating_add(tether.spans.len().saturating_mul(size_of::<TetherSpan>()))
    }));
    let scans = sum_sat(view.scans.iter().map(|scan| {
        size_of::<ScanView>()
            .saturating_add(scan.radars.len().saturating_mul(size_of::<RadarView>()))
    }));
    units
        .saturating_add(players)
        .saturating_add(skipped)
        .saturating_add(tethers)
        .saturating_add(scans)
        .saturating_add(
            view.projectiles
                .len()
                .saturating_mul(size_of::<ProjectileView>()),
        )
        .saturating_add(view.felled_trees.len().saturating_mul(size_of::<u32>()))
        .saturating_add(view.planted_trees.len().saturating_mul(size_of::<Vec2>()))
        .saturating_add(
            view.planted_tree_states
                .len()
                .saturating_mul(size_of::<PlantedTreeView>()),
        )
        .saturating_add(view.loot.len().saturating_mul(size_of::<LootView>()))
        .saturating_add(view.aggro.len().saturating_mul(size_of::<AggroView>()))
        .saturating_add(
            view.order_delays
                .len()
                .saturating_mul(size_of::<OrderDelayView>()),
        )
        .saturating_add(view.stock.len().saturating_mul(size_of::<StockView>()))
        .saturating_add(view.talents.len().saturating_mul(size_of::<TalentView>()))
        .saturating_add(
            view.teleports
                .len()
                .saturating_mul(size_of::<TeleportView>()),
        )
        .saturating_add(view.glyphs.len().saturating_mul(size_of::<GlyphView>()))
        .saturating_add(view.runes.len().saturating_mul(size_of::<RuneView>()))
        .saturating_add(view.pools.len().saturating_mul(size_of::<PoolView>()))
        .saturating_add(view.lairs.len().saturating_mul(size_of::<LairView>()))
        .saturating_add(
            view.relocate_warnings
                .len()
                .saturating_mul(size_of::<RelocateWarning>()),
        )
        .saturating_add(
            view.ground_zones
                .len()
                .saturating_mul(size_of::<GroundZoneView>()),
        )
}

fn unit_weight(unit: &UnitView) -> usize {
    size_of::<UnitView>()
        .saturating_add(
            unit.abilities
                .len()
                .saturating_mul(size_of::<AbilityView>()),
        )
        .saturating_add(
            unit.items
                .len()
                .saturating_mul(size_of::<Option<ItemView>>()),
        )
        .saturating_add(unit.effects.len().saturating_mul(size_of::<EffectView>()))
        .saturating_add(unit.queue.len().saturating_mul(size_of::<Order>()))
}

fn player_weight(player: &PlayerView) -> usize {
    size_of::<PlayerView>()
        .saturating_add(player.stash.as_ref().map_or(0, |stash| {
            stash.len().saturating_mul(size_of::<Option<ItemView>>())
        }))
        .saturating_add(player.courier_bag.as_ref().map_or(0, |bag| {
            bag.len().saturating_mul(size_of::<Option<ItemView>>())
        }))
        .saturating_add(player.kit.as_ref().map_or(0, |kit| {
            kit.abilities
                .len()
                .saturating_mul(size_of::<AbilityView>())
                .saturating_add(
                    kit.items
                        .len()
                        .saturating_mul(size_of::<Option<ItemView>>()),
                )
        }))
        .saturating_add(player.neutral_offer.as_ref().map_or(0, |offer| {
            offer
                .artifacts
                .len()
                .saturating_mul(size_of::<ItemId>())
                .saturating_add(
                    offer
                        .enchantments
                        .len()
                        .saturating_mul(size_of::<NeutralEnchantmentView>()),
                )
        }))
}
