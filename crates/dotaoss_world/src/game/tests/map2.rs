//! Map2 geometry, waves, and end-of-tick match completion.

use dotaoss_core::{
    CellGrid, DOTA_ID, default_rules, fountain_landing_aim, lane_polyline, lane_route, map_of,
    rules, rules_for, solo_mid_rules,
};

use crate::game::{
    Clearance, Command, Entity, MatchConfig, World, lane_routes, terrain_of, tree_positions,
    wire_id,
};
use dotaoss_proto::{
    DamageKind, ItemId, MapId, ObjectiveSet, Order, RulePreset, RuneSet, SlotId, Team, UnitKind,
};

use super::support::{self, fiend_against_fiend};

const MID_MAP: MapId = DOTA_ID;
fn config(map: MapId) -> MatchConfig {
    config_preset(map, RulePreset::SoloMid)
}

fn config_default(map: MapId) -> MatchConfig {
    let mut r = default_rules(map_of(map));
    r.objectives = ObjectiveSet::NONE;
    r.runes = RuneSet::NONE;
    MatchConfig {
        starting_gold_lost: Vec::new(),
        economy_events: Vec::new(),
        match_id: 23,
        stream: 23,
        master_key: [17; 32],
        picks: fiend_against_fiend(),
        map,
        rules: r,
        ack_timeout_ticks: 150,
        ..support::config()
    }
}

fn config_preset(map: MapId, preset: RulePreset) -> MatchConfig {
    MatchConfig {
        starting_gold_lost: Vec::new(),
        economy_events: Vec::new(),
        match_id: 23,
        stream: 23,
        master_key: [17; 32],
        picks: fiend_against_fiend(),
        map,
        rules: rules_for(map, preset),
        ack_timeout_ticks: 150,
        ..support::config()
    }
}

fn match_world(map: MapId) -> World {
    let config = config(map);
    let world = World::for_match(&crate::KITS, &config, config.rng());
    assert_eq!(world.seats.len(), 2);
    assert_eq!(world.victor(), None);
    world
}

fn match_world_default(map: MapId) -> World {
    let config = config_default(map);
    let world = World::for_match(&crate::KITS, &config, config.rng());
    assert_eq!(world.seats.len(), 2);
    assert_eq!(world.victor(), None);
    world
}

fn tower(world: &World, team: Team, lane: u8) -> Entity {
    world
        .entities
        .iter()
        .find(|&entity| {
            world.kind.get(entity) == Some(&UnitKind::Tower)
                && world.team.get(entity) == Some(&team)
                && world.lane.get(entity).is_some_and(|value| value.0 == lane)
                && world.tier.get(entity).is_some_and(|value| value.0 == 1)
        })
        .expect("a tier-one tower on the requested lane")
}

fn lethal_hit(world: &mut World, victim: Entity) {
    assert!(world.alive(victim));
    assert!(
        !world
            .stats
            .get(victim)
            .expect("settled victim")
            .invulnerable
    );
    world.push_hit(None, victim, 30_000, DamageKind::Pure, None);
}

/// Lands a lethal hit on a side's tier-one mid tower and hands it back.
fn topple(world: &mut World, team: Team) -> Entity {
    let victim = tower(world, team, rules::LANE_MID);
    lethal_hit(world, victim);
    victim
}

/// Seat 0 buying the first item of the catalog.
fn late_buy() -> Command {
    Command::unit(
        SlotId::of::<0>(),
        None,
        Order::Buy {
            item: ItemId::BOOTS,
        },
        dotaoss_proto::QueueMode::Now,
        0,
    )
}

#[test]
fn map0_and_map2_share_every_landmark_lane_route_and_tree() {
    let full = map_of(MapId(0));
    let mid = map_of(MID_MAP);

    assert_eq!(mid.fountains, full.fountains);
    assert_eq!(mid.ancients, full.ancients);
    assert_eq!(mid.radiant_towers, full.radiant_towers);
    assert_eq!(mid.dire_towers, full.dire_towers);
    assert_eq!(mid.barracks, full.barracks);
    assert_eq!(
        mid.protection[..full.protection.len()],
        *full.protection,
        "Map2 keeps Dota's protection and adds the solo-mid rules"
    );
    assert_eq!(mid.creep_spawns, full.creep_spawns);
    assert_eq!(mid.lane_corners, full.lane_corners);
    assert_eq!(mid.lane_through_towers, full.lane_through_towers);
    assert_eq!(mid.camps, full.camps);
    let (mid_ground, full_ground) = (terrain_of(mid), terrain_of(full));
    assert_eq!(mid_ground.trees, full_ground.trees);
    assert_eq!(mid_ground.lane_clear, full_ground.lane_clear);
    assert_eq!(mid_ground.fow_blockers, full_ground.fow_blockers);
    assert_eq!(mid_ground.terrain_rle, full_ground.terrain_rle);
    assert_eq!(mid.lanes().collect::<Vec<_>>(), vec![0, 1, 2]);
    for lane in [rules::LANE_MID, rules::LANE_TOP, rules::LANE_BOT] {
        assert_eq!(lane_polyline(mid, lane), lane_polyline(full, lane));
        for team in [Team::Radiant, Team::Dire] {
            assert_eq!(lane_route(mid, team, lane), lane_route(full, team, lane));
        }
    }
    assert_eq!(
        lane_routes(mid, &solo_mid_rules(mid)),
        lane_routes(full, &default_rules(full))
    );
    assert!(!tree_positions(full, crate::game::terrain_of(full)).is_empty());
    assert_eq!(
        tree_positions(mid, crate::game::terrain_of(mid)),
        tree_positions(full, crate::game::terrain_of(full))
    );
}

#[test]
fn map0_and_map2_passability_terrain_and_sight_match_in_every_cell() {
    let full = World::on_map(&crate::KITS, map_of(MapId(0)));
    let mid = World::on_map_with_rules(
        &crate::KITS,
        map_of(MID_MAP),
        solo_mid_rules(map_of(MID_MAP)),
    );
    let full_field = Clearance::of_map(full.map);
    let mid_field = Clearance::of_map(mid.map);
    assert_eq!(full_field.circles(), mid_field.circles());
    assert_eq!(mid.sight_block, full.sight_block);

    for y in 0..rules::GRID_CELLS {
        for x in 0..rules::GRID_CELLS {
            let at = CellGrid::cell_center((x, y));
            assert_eq!(
                mid_field.terrain().cell_open(x, y),
                full_field.terrain().cell_open(x, y)
            );
            assert_eq!(
                mid.clearance.terrain().cell_open(x, y),
                full.clearance.terrain().cell_open(x, y)
            );
            assert_eq!(
                mid.ground.cell_walkable(x, y),
                full.ground.cell_walkable(x, y)
            );
            assert_eq!(mid.ground.tier(at), full.ground.tier(at));
            assert_eq!(mid.ground.water(at), full.ground.water(at));
        }
    }
}

#[test]
fn map0_and_map2_initial_worlds_have_identical_buildings_heroes_and_shops() {
    assert_eq!(
        map_buildings(map_of(MapId(0))),
        map_buildings(map_of(MID_MAP))
    );
    assert!(crate::game::systems::fountain_reach(&dotaoss_core::HERO) > dotaoss_proto::Fixed::ZERO);
    let full = match_world_default(MapId(0));
    let mid = match_world(MID_MAP);
    // The two differences: Map2's side tier ones stand invulnerable, and its
    // pregame is Solo Mid's, shorter, so the waits laid on the game clock (the
    // first scroll's, the Glyph's) end that much sooner.
    let side_tier_ones: Vec<_> = [Team::Radiant, Team::Dire]
        .into_iter()
        .flat_map(|team| {
            [rules::LANE_TOP, rules::LANE_BOT].map(|lane| wire_id(tower(&mid, team, lane)))
        })
        .collect();
    let longer = full.schedule().horn - mid.schedule().horn;
    let mortal = |mut view: dotaoss_proto::WorldView| {
        for unit in &mut view.units {
            if side_tier_ones.contains(&unit.id) {
                unit.statuses.bits &= !(dotaoss_proto::StatusFlags::INVULNERABLE
                    | dotaoss_proto::StatusFlags::NO_HEALTH_BAR);
            }
            if let Some(scroll) = unit.town_portal.as_mut()
                && let Some(cd) = scroll.own.as_mut().and_then(|own| own.cooldown.as_mut())
            {
                cd.left = dotaoss_proto::Ticks::new(cd.left.count() + longer);
                cd.total = cd.left;
            }
        }
        view.clock.game -= longer as i32;
        for glyph in &mut view.glyphs {
            if let Some(after) = glyph.ready_after.as_mut() {
                *after = dotaoss_proto::Ticks::new(after.count() + longer);
            }
        }
        for scan in &mut view.scans {
            if let Some(after) = scan.next_charge_in.as_mut() {
                *after = dotaoss_proto::Ticks::new(after.count() + longer);
            }
        }
        view
    };

    assert_eq!(mortal(mid.view_full()), full.view_full());
    for team in [Team::Radiant, Team::Dire] {
        assert_eq!(mortal(mid.view(team)), full.view(team));
        assert_eq!(
            fountain_landing_aim(mid.map, team),
            fountain_landing_aim(full.map, team)
        );
    }
    let full_info = config_default(MapId(0)).info();
    let mid_info = config(MID_MAP).info();
    let full_geom = dotaoss_core::match_info::MatchGeometry::new(&full_info).expect("full");
    let mid_geom = dotaoss_core::match_info::MatchGeometry::new(&mid_info).expect("mid");
    assert_eq!(mid_info.map_edition, full_info.map_edition);
    assert_eq!(mid_geom.trees(), full_geom.trees());
    assert_eq!(mid_geom.terrain_rle(), full_geom.terrain_rle());
    assert_eq!(mid_geom.opaque_cells(), full_geom.opaque_cells());
    assert_eq!(mid_geom.shop(), full_geom.shop());
}

#[test]
fn invalid_rule_overrides_are_refused_by_match_config() {
    use crate::game::{MAX_DEATH_LIMIT_OVERRIDE, MAX_FIXED_RESPAWN_OVERRIDE, MatchConfigError};

    let mut cfg = config(MID_MAP);
    cfg.death_limit_override = Some(0);
    assert_eq!(
        cfg.validate(),
        Err(MatchConfigError::DeathLimitOverride { limit: 0 })
    );

    cfg.death_limit_override = Some(MAX_DEATH_LIMIT_OVERRIDE + 1);
    assert_eq!(
        cfg.validate(),
        Err(MatchConfigError::DeathLimitOverride {
            limit: MAX_DEATH_LIMIT_OVERRIDE + 1
        })
    );

    cfg.death_limit_override = None;
    cfg.fixed_respawn_override = Some(0);
    assert_eq!(
        cfg.validate(),
        Err(MatchConfigError::FixedRespawnOverride { ticks: 0 })
    );

    cfg.fixed_respawn_override = Some(MAX_FIXED_RESPAWN_OVERRIDE + 1);
    assert_eq!(
        cfg.validate(),
        Err(MatchConfigError::FixedRespawnOverride {
            ticks: MAX_FIXED_RESPAWN_OVERRIDE + 1
        })
    );
}

#[test]
fn rule_overrides_change_world_hash_only_when_set() {
    let base_cfg = config(MID_MAP);
    let base_hash = World::for_match(&crate::KITS, &base_cfg, base_cfg.rng()).hash();

    let mut death_cfg = config(MID_MAP);
    death_cfg.death_limit_override = Some(4);
    let death_hash = World::for_match(&crate::KITS, &death_cfg, death_cfg.rng()).hash();
    assert_ne!(base_hash, death_hash);

    let mut respawn_cfg = config(MID_MAP);
    respawn_cfg.fixed_respawn_override = Some(150);
    let respawn_hash = World::for_match(&crate::KITS, &respawn_cfg, respawn_cfg.rng()).hash();
    assert_ne!(base_hash, respawn_hash);
    assert_ne!(death_hash, respawn_hash);
}

#[test]
fn map2_terminal_step_and_advance_freeze_world_and_ignore_shop_orders() {
    for loser in [Team::Radiant, Team::Dire] {
        let mut world = match_world(MID_MAP);
        topple(&mut world, loser);
        world.advance_trusted(&[]);
        assert!(world.victor().is_some());
        let before = world.hash();
        let view = world.view_full();
        let stats = world.match_stats();

        let events = world.advance_trusted(&[late_buy().into()]);
        let stepped = world.step();

        assert!(events.is_empty());
        assert!(stepped.is_empty());
        assert_eq!(world.hash(), before);
        assert_eq!(world.view_full(), view);
        assert_eq!(world.match_stats(), stats);
    }
}

#[test]
fn map2_step_and_match_advance_share_completion_events_stats_and_hash() {
    for loser in [Some(Team::Radiant), Some(Team::Dire), None] {
        let mut direct = match_world(MID_MAP);
        let mut adapter = match_world(MID_MAP);
        for world in [&mut direct, &mut adapter] {
            if let Some(team) = loser {
                topple(world, team);
            } else {
                topple(world, Team::Radiant);
                topple(world, Team::Dire);
            }
        }

        let direct_events = direct.step();
        let adapter_events = adapter.advance_trusted(&[]);

        assert!(direct.victor().is_some());
        assert_eq!(direct.victor(), adapter.victor());
        assert_eq!(direct.match_stats(), adapter.match_stats());
        assert_eq!(direct.hash(), adapter.hash());
        assert_eq!(direct.view_full(), adapter.view_full());
        assert_eq!(direct_events.len(), adapter_events.len());
        for (direct, adapter) in direct_events.iter().zip(&adapter_events) {
            assert_eq!(direct.kind(), adapter.kind());
            assert_eq!(direct.visible_to(), adapter.visible_to());
        }
    }
}

#[test]
fn check_match_rules_rejects_out_of_range_death_limit_respawn_and_pregame() {
    let base = dotaoss_core::rules_for(MapId(0), dotaoss_proto::RulePreset::SoloMid);
    assert!(crate::game::check_match_rules(MapId(0), base, false).is_ok());

    let mut zero_pregame = base;
    zero_pregame.pregame_ticks = dotaoss_proto::Ticks::ZERO;
    assert!(
        crate::game::check_match_rules(MapId(0), zero_pregame, false).is_ok(),
        "pregame_ticks=0 must match client rule and be accepted"
    );

    let mut over_death = base;
    let bad_death = crate::game::MAX_DEATH_LIMIT_OVERRIDE + 1;
    over_death.death_limit = bad_death;
    let err = crate::game::check_match_rules(MapId(0), over_death, false)
        .expect_err("death_limit above MAX_DEATH_LIMIT_OVERRIDE must be refused");
    let text = err.to_string();
    assert!(
        text.contains(&bad_death.to_string())
            && text.contains(&crate::game::MAX_DEATH_LIMIT_OVERRIDE.to_string()),
        "error must print value and limit: {text}"
    );

    for bad_respawn in [0, crate::game::MAX_FIXED_RESPAWN_OVERRIDE + 1] {
        let mut bad = base;
        bad.fixed_respawn_ticks = Some(dotaoss_proto::Ticks::new(bad_respawn));
        let err = crate::game::check_match_rules(MapId(0), bad, false)
            .expect_err("out-of-range fixed_respawn_ticks must be refused");
        let text = err.to_string();
        assert!(
            text.contains(&bad_respawn.to_string())
                && text.contains(&crate::game::MAX_FIXED_RESPAWN_OVERRIDE.to_string()),
            "error must print value and limit: {text}"
        );
    }

    for bad_pregame in [dotaoss_core::rules::MAX_PREGAME_TICKS + 1, u32::MAX] {
        let mut bad = base;
        bad.pregame_ticks = dotaoss_proto::Ticks::new(bad_pregame);
        let err = crate::game::check_match_rules(MapId(0), bad, false)
            .expect_err("out-of-range pregame_ticks must be refused");
        let text = err.to_string();
        assert!(
            text.contains(&bad_pregame.to_string())
                && text.contains(&dotaoss_core::rules::MAX_PREGAME_TICKS.to_string()),
            "error must print value and limit: {text}"
        );
    }
}

/// Buildings a map stands up: its towers, its barracks, both fountains, and
/// whatever Ancients it has.
fn map_buildings(map: &dotaoss_core::MapDef) -> usize {
    map.radiant_towers.len()
        + map.dire_towers.len()
        + map.barracks[0].len()
        + map.barracks[1].len()
        + map.fillers[0].len()
        + map.fillers[1].len()
        + 2
        + map.ancients.iter().flatten().count()
}
