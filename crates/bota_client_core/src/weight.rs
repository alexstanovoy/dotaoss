//! Decoded heap weight accounting shared by browser [`Inbox`](crate::Inbox) and native socket
//! [`Net`](crate::Net) inboxes.

use std::mem::size_of;

use bota_proto::{
    AbilityView, AggroView, Body, EffectView, EntityId, EventKind, GlyphView, GoldAward,
    GroundZoneView, HeroId, ItemId, ItemView, LairView, LobbySlot, LootView, MatchInfo, MatchLeave,
    MatchStats, NeutralCraftingView, NeutralEnchantmentView, Order, OrderDelayView, Pick,
    PlayerView, PoolView, ProjectileView, RadarView, RelocateWarning, RuneView, ServerMsg,
    ShopEntry, ShopZoneView, SkippedTick, SlotOrder, SlotStats, StockView, TalentView,
    TeleportView, TetherSpan, TetherView, UnitView, Vec2, WorldView, payload_len,
};

/// What a skipped tick is counted as besides its events.
pub(crate) const SKIPPED_TICK_COST: usize = 32;

/// What a held message is counted as: the larger of its wire length and decoded heap weight.
pub(crate) fn message_weight(message: &ServerMsg) -> usize {
    let wire = payload_len(message).unwrap_or(bota_proto::MAX_PAYLOAD_LEN);
    wire.max(decoded_weight(message))
}

/// What a skipped tick's events are counted as: what they take decoded, not what they were on the
/// wire.
pub(crate) fn skipped_cost(skipped: &SkippedTick) -> usize {
    SKIPPED_TICK_COST + skipped.events.iter().map(event_cost).sum::<usize>()
}

/// What one event takes: itself and the heap data of the few variants that own some (a death's gold
/// awards and credited hero, a scan's radars, neutral crafting offers; the rest are plain values).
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

fn decoded_weight(message: &ServerMsg) -> usize {
    let heap = match message {
        ServerMsg::Events { events, .. } => events.iter().map(event_cost).sum(),
        ServerMsg::Snapshot { view } => snapshot_weight(view),
        ServerMsg::Orders { orders, .. } => orders.len() * size_of::<SlotOrder>(),
        ServerMsg::Scenery { trees, .. } => trees.len() * size_of::<Vec2>(),
        ServerMsg::LobbyState {
            slots,
            heroes,
            pick,
            ..
        } => {
            let cm_heap = match pick {
                bota_proto::PickPhase::CaptainsMode(cm) => {
                    (cm.bans.len() + cm.radiant_picks.len() + cm.dire_picks.len())
                        * size_of::<HeroId>()
                }
                _ => 0,
            };
            slots
                .iter()
                .map(|slot| size_of::<LobbySlot>() + slot.name.len())
                .sum::<usize>()
                + heroes.len() * size_of::<HeroId>()
                + cm_heap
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
    units
        + players
        + skipped
        + tethers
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
}

#[cfg(test)]
mod tests {
    use bota_proto::{
        EntityId, Inflictor, ItemId, MapId, MatchInfo, ObjectiveSet, RuneSet, ServerMsg, ShopEntry,
        ShopZoneView, Team, TetherSpan, TetherView, TickMode, Vec2, WorldView,
    };

    use super::*;

    fn empty_match_info() -> MatchInfo {
        MatchInfo {
            match_id: 1,
            map: MapId(0),
            tick_rate: 30,
            trees: Vec::new(),
            terrain_cells: 128,
            terrain_rle: vec![(16_384, 0x80)],
            opaque_cells: Vec::new(),
            mode: TickMode::Lockstep,
            picks: Vec::new(),
            shop: Vec::new(),
            fountains: [Vec2::ZERO; 2],
            secret_shops: Vec::new(),
            neutral_items: false,
            cheats: false,
            catalogue: bota_core::Catalogue::FULL.prefix(),
            rules: bota_proto::MatchRules {
                pregame_ticks: 0,
                shop_range: 0,
                objectives: ObjectiveSet::NONE,
                runes: RuneSet::NONE,
                universal_shop: false,
                ..bota_core::rules_for(MapId(0), bota_proto::RulePreset::SoloMid)
            },
        }
    }

    #[test]
    fn match_start_and_snapshot_weights_include_nested_shop_and_tether_spans() {
        let base_info = empty_match_info();
        let base_start = message_weight(&ServerMsg::MatchStart {
            info: base_info.clone(),
        });
        let mut rich_info = base_info;
        rich_info.shop.push(ShopEntry {
            id: ItemId::BOOTS,
            cost: 500,
            components: vec![ItemId::IRON_BRANCH; 4],
            alternatives: vec![vec![ItemId::MANGO; 3], vec![ItemId::CLARITY; 2]],
            secret_shop: false,
        });
        rich_info.secret_shops.push(ShopZoneView {
            pos: Vec2::ZERO,
            corners: vec![Vec2::ZERO; 4],
        });
        let rich_start = message_weight(&ServerMsg::MatchStart { info: rich_info });
        let expected_nested = size_of::<ShopEntry>()
            + 4 * size_of::<ItemId>()
            + 2 * size_of::<Vec<ItemId>>()
            + 5 * size_of::<ItemId>()
            + size_of::<ShopZoneView>()
            + 4 * size_of::<Vec2>();
        assert_eq!(rich_start - base_start, expected_nested);

        let base_snap = message_weight(&ServerMsg::Snapshot {
            view: WorldView::default(),
        });
        let span = TetherSpan {
            start: Vec2::ZERO,
            end: Vec2::from_ints(100, 0),
            reaches_source: true,
            reaches_head: true,
        };
        let mut rich_view = WorldView::default();
        rich_view.tethers.push(TetherView {
            id: EntityId {
                idx: 1,
                generation: 1,
            },
            inflictor: Inflictor::Item(ItemId::BOOTS),
            viewer: Team::Radiant,
            source: None,
            head: None,
            spans: vec![span; 8],
        });
        let rich_snap = message_weight(&ServerMsg::Snapshot { view: rich_view });
        assert_eq!(
            rich_snap - base_snap,
            size_of::<TetherView>() + 8 * size_of::<TetherSpan>()
        );
    }
}
