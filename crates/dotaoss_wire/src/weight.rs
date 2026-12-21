//! Decoded heap weight accounting shared by browser [`Inbox`](crate::Inbox) and native socket
//! [`Net`](crate::Net) inboxes.

use std::mem::size_of;

use dotaoss_proto::{
    AbilityDraftSnapshot, AbilityId, AbilityView, AggroView, Body, CaptainsModeState,
    DraftAbilitySlot, DraftHeroSlot, EffectView, EntityId, EventKind, FullRecord, GlyphView,
    GoldAward, GroundZoneView, HeroId, ItemId, ItemView, LairView, LobbySlot, LootView, MatchInfo,
    MatchLeave, MatchStats, NeutralEnchantmentView, Order, OrderDelayView, Pick, PickPhase,
    PlantedTreeView, PlayerView, PoolView, ProjectileView, RadarView, RelocateWarning, RuneView,
    ScanView, SeatDraftState, ServerMsg, ShopEntry, ShopZoneView, SideRecord, SkippedTick,
    SlotOrder, SlotStats, StockView, TalentView, TeleportView, TetherSpan, TetherView, UnitView,
    Vec2, WorldView, payload_len,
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
        ServerMsg::Tick(record) => size_of::<SideRecord>()
            .saturating_add(snapshot_weight(&record.view))
            .saturating_add(sum_sat(record.events.iter().map(event_cost)))
            .saturating_add(record.orders.len().saturating_mul(size_of::<SlotOrder>())),
        ServerMsg::Spectate(record) => size_of::<FullRecord>()
            .saturating_add(snapshot_weight(&record.view))
            .saturating_add(sum_sat(record.events.iter().map(event_cost))),
        ServerMsg::Orders { orders, .. } => orders.len().saturating_mul(size_of::<SlotOrder>()),
        ServerMsg::Scenery { trees, .. } => trees.len().saturating_mul(size_of::<Vec2>()),
        ServerMsg::LobbyState {
            slots,
            heroes,
            pick,
            ..
        } => {
            let phase_heap = size_of::<PickPhase>().saturating_add(match pick.as_ref() {
                PickPhase::CaptainsMode(cm) => size_of::<CaptainsModeState>().saturating_add(
                    cm.bans
                        .len()
                        .saturating_add(cm.radiant_picks.len())
                        .saturating_add(cm.dire_picks.len())
                        .saturating_mul(size_of::<HeroId>()),
                ),
                PickPhase::AbilityDraft(ad) => size_of::<AbilityDraftSnapshot>()
                    .saturating_add(
                        ad.pool
                            .heroes
                            .len()
                            .saturating_mul(size_of::<DraftHeroSlot>()),
                    )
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
            });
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

#[cfg(test)]
mod tests {
    use super::*;
    use dotaoss_proto::{
        AbilityDraftPool, CaptainsModePhase, GameSpan, LaneSet, MapId, MatchRules, ObjectiveSet,
        RulePreset, RuneSet, Team, Tick, TickMode, Ticks,
    };

    #[test]
    fn decoded_weight_charges_boxed_server_msg_payloads() {
        let tick_msg = ServerMsg::Tick(Box::new(SideRecord::empty(Team::Radiant)));
        assert_eq!(
            decoded_weight(&tick_msg),
            size_of::<ServerMsg>() + size_of::<SideRecord>()
        );
        assert!(message_weight(&tick_msg) >= size_of::<ServerMsg>() + size_of::<SideRecord>());

        let spectate_msg = ServerMsg::Spectate(Box::new(FullRecord::new(
            Tick::ZERO,
            WorldView::default(),
            Vec::new(),
        )));
        assert_eq!(
            decoded_weight(&spectate_msg),
            size_of::<ServerMsg>() + size_of::<FullRecord>()
        );
        assert!(message_weight(&spectate_msg) >= size_of::<ServerMsg>() + size_of::<FullRecord>());

        let waiting_lobby = ServerMsg::LobbyState {
            slots: Vec::new(),
            same_heroes: false,
            pick: Box::new(PickPhase::Waiting),
            heroes: Vec::new(),
        };
        assert_eq!(
            decoded_weight(&waiting_lobby),
            size_of::<ServerMsg>() + size_of::<PickPhase>()
        );

        let cm_lobby = ServerMsg::LobbyState {
            slots: Vec::new(),
            same_heroes: false,
            pick: Box::new(PickPhase::CaptainsMode(Box::new(CaptainsModeState {
                phase: CaptainsModePhase::Intro,
                first_pick: Team::Radiant,
                radiant_captain: None,
                dire_captain: None,
                bans: Vec::new(),
                radiant_picks: Vec::new(),
                dire_picks: Vec::new(),
                phase_left: GameSpan::ZERO,
                radiant_reserve: GameSpan::ZERO,
                dire_reserve: GameSpan::ZERO,
            }))),
            heroes: Vec::new(),
        };
        assert_eq!(
            decoded_weight(&cm_lobby),
            size_of::<ServerMsg>() + size_of::<PickPhase>() + size_of::<CaptainsModeState>()
        );

        let ad_lobby = ServerMsg::LobbyState {
            slots: Vec::new(),
            same_heroes: false,
            pick: Box::new(PickPhase::AbilityDraft(Box::new(AbilityDraftSnapshot {
                pool: AbilityDraftPool::default(),
                seats: Vec::new(),
                round: 0,
                turn: 0,
                active_slot: None,
                left: GameSpan::ZERO,
            }))),
            heroes: Vec::new(),
        };
        assert_eq!(
            decoded_weight(&ad_lobby),
            size_of::<ServerMsg>() + size_of::<PickPhase>() + size_of::<AbilityDraftSnapshot>()
        );

        let match_start = ServerMsg::MatchStart {
            info: Box::new(MatchInfo {
                match_id: 1,
                map: MapId::DOTA,
                tick_rate: 30,
                trees: Vec::new(),
                terrain_cells: 0,
                terrain_rle: Vec::new(),
                opaque_cells: Vec::new(),
                mode: TickMode::Realtime,
                picks: Vec::new(),
                shop: Vec::new(),
                fountains: [Vec2::ZERO; 2],
                cheats: false,
                catalogue: 0,
                secret_shops: Vec::new(),
                neutral_items: false,
                rules: MatchRules {
                    preset: RulePreset::Default,
                    wave_lanes: LaneSet::NONE,
                    objectives: ObjectiveSet::NONE,
                    runes: RuneSet::NONE,
                    opening_runes: false,
                    pregame_ticks: Ticks::ZERO,
                    universal_shop: false,
                    shop_range: 0,
                    free_purchases: false,
                    death_limit: 0,
                    tower_ends_it: false,
                    side_towers_invulnerable: false,
                    base_blockers: false,
                    simultaneous_end: false,
                    default_hero: None,
                    fixed_respawn_ticks: None,
                    respawn_where_fell: false,
                    use_hero_starts: false,
                    needs_cheats: false,
                    easy_buy: false,
                },
            }),
        };
        assert_eq!(
            decoded_weight(&match_start),
            size_of::<ServerMsg>() + size_of::<MatchInfo>()
        );
    }
}
