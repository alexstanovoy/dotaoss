//! Map2 geometry, waves, and end-of-tick match completion.

use bota_core::{
    CellGrid, DOTA_ID, MAPS, SOLO_MID_TICK_CAP, default_rules, fountain_landing_aim, item_def,
    lane_polyline, lane_route, map_of, passive_gold_by, rules, rules_for, solo_mid_rules,
    wave_plan,
};

use crate::game::{
    Clearance, Command, Entity, Event, EventVisibility, MatchConfig, Seat, World, lane_routes,
    terrain_of, tree_positions, wire_id,
};
use bota_proto::{
    DamageKind, EventKind, Fixed, HeroId, ItemId, MapId, ObjectiveSet, Order, ReplayRecord,
    RulePreset, RuneSet, ServerMsg, SlotId, Team, TickMode, UnitKind, Vec2, decode_payload,
    encode_frame_to_vec,
};

use super::support::{self, advance_validated, fiend_against_fiend};

const MID_MAP: MapId = DOTA_ID;
/// Solo Mid's clock: Solo Mid's pregame.
const SCHEDULE: rules::Schedule = rules::Schedule::of(rules::SOLO_MID_PREGAME_TICKS);
const TWENTY_MINUTES: u32 = SOLO_MID_TICK_CAP;
const WAVE_AT_TWENTY_MINUTES: u32 =
    (TWENTY_MINUTES - SCHEDULE.first_wave()) / rules::WAVE_PERIOD_TICKS + 1;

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
    let world = World::for_match(&config, config.rng());
    assert_eq!(world.seats.len(), 2);
    assert_eq!(world.victor(), None);
    world
}

fn match_world_default(map: MapId) -> World {
    let config = config_default(map);
    let world = World::for_match(&config, config.rng());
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
    Command {
        slot: SlotId(0),
        unit: None,
        order: Order::Buy {
            item: ItemId::BOOTS,
        },
        queue: false,
        seq: 0,
    }
}

fn assert_destroyed(events: &[Event], victim: Entity, team: Team) {
    let destroyed = events
        .iter()
        .filter(|event| {
            matches!(
                event.kind(),
                EventKind::StructureDestroyed { unit, team: lost, .. }
                    if unit == wire_id(victim) && lost == team
            )
        })
        .collect::<Vec<_>>();
    assert_eq!(destroyed.len(), 1);
    assert_eq!(destroyed[0].visible_to(), EventVisibility::Everyone);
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
    let full = World::on_map(map_of(MapId(0)));
    let mid = World::on_map_with_rules(map_of(MID_MAP), solo_mid_rules(map_of(MID_MAP)));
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
    let mortal = |mut view: bota_proto::WorldView| {
        for unit in &mut view.units {
            if side_tier_ones.contains(&unit.id) {
                unit.statuses.bits &= !bota_proto::StatusFlags::INVULNERABLE;
            }
            if let Some(scroll) = unit.town_portal.as_mut() {
                scroll.cooldown_left += longer;
            }
        }
        for glyph in &mut view.glyphs {
            if let Some(after) = glyph.ready_after.as_mut() {
                *after += longer;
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
    assert_eq!(mid_info.trees, full_info.trees);
    assert_eq!(mid_info.terrain_rle, full_info.terrain_rle);
    assert_eq!(mid_info.opaque_cells, full_info.opaque_cells);
    assert_eq!(mid_info.shop, full_info.shop);
}

#[test]
fn map2_spawns_only_mid_waves_for_both_sides_through_twenty_minutes() {
    let map = map_of(MID_MAP);
    for wave in 1..=WAVE_AT_TWENTY_MINUTES {
        let mut world = World::on_map_with_rules(map, solo_mid_rules(map_of(MID_MAP)));
        world.tick = world.schedule().first_wave() + (wave - 1) * rules::WAVE_PERIOD_TICKS;
        let plan = wave_plan(wave);
        let per_side = (plan.melee + plan.ranged + plan.siege) as usize;

        world.spawn_waves();

        for team in [Team::Radiant, Team::Dire] {
            let creeps = world
                .entities
                .iter()
                .filter(|&entity| {
                    world.march.get(entity).is_some() && world.team.get(entity) == Some(&team)
                })
                .collect::<Vec<_>>();
            assert_eq!(creeps.len(), per_side, "wave {wave}, {team:?}");
            for creep in creeps {
                assert_eq!(
                    world.lane.get(creep).map(|lane| lane.0),
                    Some(rules::LANE_MID)
                );
            }
        }
    }
}

#[test]
fn map2_pregame_and_between_wave_ticks_spawn_no_lane_creeps() {
    for tick in [0, SCHEDULE.first_wave() - 1, SCHEDULE.first_wave() + 1] {
        let mut world = World::on_map_with_rules(map_of(MID_MAP), solo_mid_rules(map_of(MID_MAP)));
        world.tick = tick;

        world.spawn_waves();

        assert!(
            !world
                .entities
                .iter()
                .any(|entity| world.march.get(entity).is_some())
        );
    }
}

#[test]
fn map2_first_hero_death_allows_respawn_and_second_death_loses() {
    for (seat, winner) in [(0, Team::Dire), (1, Team::Radiant)] {
        let mut world = match_world(MID_MAP);
        let first = world.seats[seat].unit.expect("first life");
        lethal_hit(&mut world, first);

        world.advance_trusted(&[]);

        assert_eq!(world.seats[seat].deaths, 1);
        assert_eq!(world.victor(), None);
        assert!(world.seats[seat].dead());
        world.seats[seat].respawn_left = 1;
        world.advance_trusted(&[]);
        let second = world.seats[seat].unit.expect("second life respawned");
        assert_eq!(second, first, "the same hero, as Dota's");
        // Risen at its fountain it is untouchable until its player gives it
        // a command, as Dota's.
        world.advance_trusted(&[crate::game::Command {
            slot: world.seats[seat].slot,
            unit: None,
            order: bota_proto::Order::Move {
                target: bota_proto::Target::None,
            },
            queue: false,
            seq: 0,
        }]);
        lethal_hit(&mut world, second);
        world.advance_trusted(&[]);
        assert_eq!(world.seats[seat].deaths, 2);
        assert_eq!(world.victor(), Some(winner));
    }
}

#[test]
fn map2_hero_lives_are_counted_per_side_across_seats() {
    let mut world = match_world(MID_MAP);
    let slot = SlotId(2);
    let mut teammate = Seat::new(
        slot,
        Team::Radiant,
        HeroId::SHADOW_FIEND,
        0,
        rules::STASH_SLOTS,
    );
    teammate.unit = Some(world.spawn_hero(
        Team::Radiant,
        Vec2::from_ints(5000, 5000),
        slot,
        HeroId::SHADOW_FIEND,
    ));
    teammate.deaths = 1;
    world.seats.push(teammate);
    let victim = world.seats[0].unit.expect("Radiant hero");
    lethal_hit(&mut world, victim);

    world.advance_trusted(&[]);

    assert_eq!(world.seats[0].deaths, 1);
    assert_eq!(world.seats[2].deaths, 1);
    assert_eq!(world.victor(), Some(Team::Dire));
}

#[test]
fn map2_first_mid_tower_loss_ends_with_public_structure_reason() {
    for (loser, winner) in [(Team::Radiant, Team::Dire), (Team::Dire, Team::Radiant)] {
        let mut world = match_world(MID_MAP);
        let victim = tower(&world, loser, rules::LANE_MID);
        lethal_hit(&mut world, victim);

        let events = world.advance_trusted(&[]);

        assert_eq!(world.victor(), Some(winner));
        assert_destroyed(&events, victim, loser);
        assert_eq!(world.seats[0].deaths, 0);
        assert_eq!(world.seats[1].deaths, 0);
    }
}

#[test]
fn map2_side_tier_ones_stand_invulnerable_as_in_dotas_solo_mid() {
    for team in [Team::Radiant, Team::Dire] {
        for lane in [rules::LANE_TOP, rules::LANE_BOT] {
            let mut world = match_world(MID_MAP);
            let victim = tower(&world, team, lane);
            let hp = world.health.get(victim).expect("standing").hp;
            for _ in 0..3 {
                world.push_hit(None, victim, 30_000, DamageKind::Pure, None);
                world.advance_trusted(&[]);
            }
            assert!(world.alive(victim), "{team:?} lane {lane} stands");
            assert_eq!(
                world.health.get(victim).expect("standing").hp,
                hp,
                "and takes nothing"
            );
            assert_eq!(world.victor(), None, "so the match goes on");
            let mut full = match_world_default(MapId(0));
            let same = tower(&full, team, lane);
            lethal_hit(&mut full, same);
            full.advance_trusted(&[]);
            assert!(!full.alive(same), "the full map's falls to the same blow");
        }
    }
}

#[test]
fn map2_immortal_structures_survive_sustained_attack_and_the_match_goes_on() {
    let mut cfg = config(MID_MAP);
    cfg.immortal_structures = true;
    let mut world = World::for_match(&cfg, cfg.rng());
    let victim = tower(&world, Team::Dire, rules::LANE_MID);
    let mut felt = 0;
    for _ in 0..30 {
        world.push_hit(None, victim, 30_000, DamageKind::Pure, None);
        let events = world.advance_trusted(&[]);
        felt += events
            .iter()
            .filter(|event| matches!(&event.kind(), EventKind::Damaged { target, amount, .. } if *target == wire_id(victim) && *amount > 0))
            .count();
        assert!(world.alive(victim));
        assert!(world.health.get(victim).expect("health").hp >= Fixed::from_int(1));
        assert_eq!(world.victor(), None);
    }
    assert!(felt > 0, "the tower still takes and reports damage");
}

#[test]
fn map2_immortal_heroes_survive_lethal_blows_and_no_death_ends_the_match() {
    let mut cfg = config(MID_MAP);
    cfg.immortal_heroes = true;
    let mut world = World::for_match(&cfg, cfg.rng());
    for _ in 0..3 {
        for seat in 0..2 {
            let hero = world.seats[seat].unit.expect("hero");
            lethal_hit(&mut world, hero);
        }
        world.advance_trusted(&[]);
        for seat in 0..2 {
            let hero = world.seats[seat].unit.expect("hero");
            assert!(world.alive(hero));
            let hp = world.health.get(hero).expect("health").hp;
            assert!(
                hp >= Fixed::from_int(1) && hp < Fixed::from_int(2),
                "{hp:?}"
            );
            assert_eq!(world.seats[seat].deaths, 0);
        }
        assert_eq!(world.victor(), None);
    }
}

#[test]
fn map2_courier_death_does_not_spend_a_hero_life_or_end_the_match() {
    let mut world = match_world(MID_MAP);
    let courier = world.seats[0].courier.expect("Radiant courier");
    world.bury(vec![(courier, None)], &mut Vec::new());

    world.advance_trusted(&[]);

    assert!(!world.alive(courier));
    assert_eq!(world.seats[0].deaths, 0);
    assert_eq!(world.victor(), None);
}

#[test]
fn death_limit_override_allows_earlier_deaths_and_ends_on_override_cap() {
    let mut cfg = config(MID_MAP);
    cfg.death_limit_override = Some(4);
    cfg.fixed_respawn_override = Some(150);
    let mut world = World::for_match(&cfg, cfg.rng());

    for death in 1..=3 {
        let hero = world.seats[0].unit.expect("Radiant hero");
        world.transform.get_mut(hero).expect("transform").pos = Vec2::ZERO;
        if let Some(mods) = world.modifiers.get_mut(hero) {
            *mods = Default::default();
        }
        world.settle();
        lethal_hit(&mut world, hero);
        world.advance_trusted(&[]);
        assert_eq!(world.seats[0].deaths, death);
        assert_eq!(
            world.victor(),
            None,
            "death {death} must not end a 4-death match"
        );
        assert_eq!(world.seats[0].respawn_left, 150);
        for _ in 0..150 {
            world.advance_trusted(&[]);
        }
        assert!(world.alive(hero), "hero respawns after 150 ticks");
    }

    let hero = world.seats[0].unit.expect("Radiant hero");
    world.transform.get_mut(hero).expect("transform").pos = Vec2::ZERO;
    if let Some(mods) = world.modifiers.get_mut(hero) {
        *mods = Default::default();
    }
    world.settle();
    lethal_hit(&mut world, hero);
    world.advance_trusted(&[]);
    assert_eq!(world.seats[0].deaths, 4);
    assert_eq!(world.victor(), Some(Team::Dire));
}

#[test]
fn fixed_respawn_override_respawns_in_exact_ticks_regardless_of_level() {
    let mut cfg = config(MID_MAP);
    cfg.death_limit_override = Some(4);
    cfg.fixed_respawn_override = Some(150);
    let mut world = World::for_match(&cfg, cfg.rng());
    world.seats[0].level = 20;

    let hero = world.seats[0].unit.expect("Radiant hero");
    lethal_hit(&mut world, hero);
    world.advance_trusted(&[]);
    assert!(!world.alive(hero));
    assert_eq!(world.seats[0].respawn_left, 150);

    for _ in 0..149 {
        world.advance_trusted(&[]);
    }
    assert!(!world.alive(hero), "still dead after 149 ticks");
    world.advance_trusted(&[]);
    assert!(world.alive(hero), "alive on tick 150");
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
    let base_hash = World::for_match(&base_cfg, base_cfg.rng()).hash();

    let mut death_cfg = config(MID_MAP);
    death_cfg.death_limit_override = Some(4);
    let death_hash = World::for_match(&death_cfg, death_cfg.rng()).hash();
    assert_ne!(base_hash, death_hash);

    let mut respawn_cfg = config(MID_MAP);
    respawn_cfg.fixed_respawn_override = Some(150);
    let respawn_hash = World::for_match(&respawn_cfg, respawn_cfg.rng()).hash();
    assert_ne!(base_hash, respawn_hash);
    assert_ne!(death_hash, respawn_hash);
}

#[test]
fn map2_both_sides_losing_on_one_tick_draw_in_either_hit_order() {
    // Per side, Radiant first: a tower loss, or else a second hero death.
    for by_tower in [[false, false], [true, true], [true, false], [false, true]] {
        for reverse in [false, true] {
            let case = format!("towers {by_tower:?}, reversed {reverse}");
            let mut world = match_world(MID_MAP);
            let mut victims = Vec::new();
            for (seat, team) in [(0, Team::Radiant), (1, Team::Dire)] {
                if by_tower[seat] {
                    victims.push(tower(&world, team, rules::LANE_MID));
                } else {
                    world.seats[seat].deaths = 1;
                    victims.push(world.seats[seat].unit.expect("second life"));
                }
            }
            if reverse {
                victims.reverse();
            }
            for victim in victims {
                lethal_hit(&mut world, victim);
            }

            let events = world.advance_trusted(&[]);

            assert_eq!(world.victor(), Some(Team::Neutral), "{case}");
            let felled = events
                .iter()
                .filter(|event| matches!(event.kind(), EventKind::StructureDestroyed { .. }))
                .count();
            assert_eq!(felled, by_tower.iter().filter(|&&t| t).count(), "{case}");
            for (seat, tower_lost) in by_tower.into_iter().enumerate() {
                let deaths = if tower_lost { 0 } else { 2 };
                assert_eq!(world.seats[seat].deaths, deaths, "{case}: seat {seat}");
            }
        }
    }
}

#[test]
fn map2_simultaneous_first_hero_deaths_do_not_end_the_match() {
    let mut world = match_world(MID_MAP);
    for seat in 0..2 {
        let victim = world.seats[seat].unit.expect("first life");
        lethal_hit(&mut world, victim);
    }

    world.advance_trusted(&[]);

    assert_eq!(world.victor(), None);
    assert_eq!(world.seats[0].deaths, 1);
    assert_eq!(world.seats[1].deaths, 1);
}

#[test]
fn map2_keeps_the_original_pregame_and_continues_at_twenty_minutes() {
    let mut world = match_world(MID_MAP);
    world.tick = TWENTY_MINUTES - 2;

    world.advance_trusted(&[]);

    assert_eq!(world.tick, TWENTY_MINUTES - 1);
    assert_eq!(world.victor(), None);
    world.advance_trusted(&[]);
    assert_eq!(
        world.tick,
        SCHEDULE.horn + 20 * 60 * rules::TICKS_PER_SECOND
    );
    assert_eq!(world.victor(), None);
    assert_eq!(world.match_stats().duration, TWENTY_MINUTES);
}

#[test]
fn map2_plays_on_past_the_ten_minute_mark() {
    let mut world = match_world(MID_MAP);
    world.tick = 18_899;

    world.advance_trusted(&[]);
    world.advance_trusted(&[]);

    assert_eq!(world.tick, 18_901);
    assert_eq!(world.victor(), None);
}

#[test]
fn every_map_sends_waves_down_distinct_lanes_it_has() {
    for map in &MAPS {
        assert!(map.lanes <= 3);
        let playable = map.playable_lanes();
        for preset in [
            RulePreset::Default,
            RulePreset::SoloMid,
            RulePreset::HeroDemo,
        ] {
            let wave_lanes = rules_for(map.id, preset).wave_lanes;
            assert!(!wave_lanes.is_empty());
            assert!(
                wave_lanes.without(playable).is_empty(),
                "map '{}' preset '{preset}' sends waves on unplayable lanes",
                map.name
            );
        }
    }
}

#[test]
fn map2_at_twenty_minutes_completes_orders_gold_waves_and_tower_death() {
    let mut world = match_world(MID_MAP);
    world.tick = TWENTY_MINUTES - 1;
    let hero = world.seats[0].unit.expect("Radiant buyer");
    let boots = ItemId::BOOTS;
    let cost = item_def(boots).expect("boots in catalog").cost;
    let gold = world.seats[0].gold;
    let victim = topple(&mut world, Team::Dire);

    let events = advance_validated(&mut world, None, Order::Buy { item: boots });

    assert!(
        world
            .inventory
            .get(hero)
            .expect("hero's bag")
            .held()
            .any(|stack| stack.id == boots)
    );
    // The tick's passive gold, and the fallen tower's team bounty.
    let since = TWENTY_MINUTES - SCHEDULE.horn;
    let passive = passive_gold_by(since) - passive_gold_by(since - 1);
    assert_eq!(
        world.seats[0].gold,
        gold - cost + passive + rules::TOWER_TIER_TEAM_BOUNTY[0]
    );
    let plan = wave_plan(WAVE_AT_TWENTY_MINUTES);
    let creeps = world
        .entities
        .iter()
        .filter(|&entity| world.march.get(entity).is_some())
        .count();
    assert_eq!(creeps, 2 * (plan.melee + plan.ranged + plan.siege) as usize);
    assert_destroyed(&events, victim, Team::Dire);
    assert_eq!(world.victor(), Some(Team::Radiant));
    assert_eq!(world.match_stats().duration, TWENTY_MINUTES);
}

#[test]
fn map2_tower_loss_before_at_and_after_twenty_minutes_wins() {
    for tick in [TWENTY_MINUTES - 2, TWENTY_MINUTES - 1, TWENTY_MINUTES] {
        let mut world = match_world(MID_MAP);
        world.tick = tick;
        let victim = topple(&mut world, Team::Radiant);

        let events = world.advance_trusted(&[]);

        assert_eq!(world.victor(), Some(Team::Dire));
        assert_eq!(world.match_stats().duration, tick + 1);
        assert_destroyed(&events, victim, Team::Radiant);
    }
}

#[test]
fn map2_second_hero_death_at_twenty_minutes_wins_after_death_accounting() {
    let mut world = match_world(MID_MAP);
    world.tick = TWENTY_MINUTES - 1;
    world.seats[0].deaths = 1;
    let victim = world.seats[0].unit.expect("second life");
    lethal_hit(&mut world, victim);

    world.advance_trusted(&[]);

    assert_eq!(world.seats[0].deaths, 2);
    assert_eq!(world.victor(), Some(Team::Dire));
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

        let events = world.advance_trusted(&[late_buy()]);
        let stepped = world.step();

        assert!(events.is_empty());
        assert!(stepped.is_empty());
        assert_eq!(world.hash(), before);
        assert_eq!(world.view_full(), view);
        assert_eq!(world.match_stats(), stats);
    }
}

#[test]
fn live_map2_plays_past_twenty_minutes_in_both_tick_modes() {
    for mode in [TickMode::Lockstep, TickMode::Realtime] {
        let mut config = config(MID_MAP);
        config.mode = mode;
        let mut world = World::for_match(&config, config.rng());
        world.tick = TWENTY_MINUTES - 1;

        assert_eq!(world.clock(), TWENTY_MINUTES - 1);
        world.advance_trusted(&[]);
        assert_eq!(world.victor(), None);
        world.step();

        assert_eq!(world.victor(), None);
        assert_eq!(world.tick, TWENTY_MINUTES + 1);
    }
}

#[test]
fn map0_spawns_waves_on_three_lanes_and_map1_on_one() {
    for (map, count) in [(MapId(0), 3), (MapId(1), 1)] {
        let mut world = World::on_map(map_of(map));
        world.tick = world.schedule().first_wave();
        let plan = wave_plan(1);

        world.spawn_waves();

        assert_eq!(
            world
                .entities
                .iter()
                .filter(|&entity| world.march.get(entity).is_some())
                .count(),
            2 * count * (plan.melee + plan.ranged + plan.siege) as usize
        );
    }
}

#[test]
fn live_map0_and_map1_play_past_twenty_minutes() {
    for map in [MapId(0), MapId(1)] {
        let mut world = match_world_default(map);
        world.tick = TWENTY_MINUTES - 1;

        world.advance_trusted(&[]);
        world.advance_trusted(&[]);

        assert_eq!(world.victor(), None);
        assert_eq!(world.tick, TWENTY_MINUTES + 1);
    }
}

#[test]
fn map0_and_map1_end_on_neither_a_tower_nor_a_second_hero_death() {
    for map in [MapId(0), MapId(1)] {
        for hero_loss in [false, true] {
            let mut world = match_world_default(map);
            let victim = if hero_loss {
                world.seats[0].deaths = 1;
                world.seats[0].unit.expect("second life")
            } else {
                tower(&world, Team::Radiant, rules::LANE_MID)
            };
            lethal_hit(&mut world, victim);

            world.advance_trusted(&[]);

            assert_eq!(world.victor(), None);
        }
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
fn map2_native_frames_and_replay_preserve_world_result_and_final_statistics() {
    for winner in [Team::Radiant, Team::Dire, Team::Neutral] {
        let mut world = match_world(MID_MAP);
        if winner == Team::Neutral {
            topple(&mut world, Team::Radiant);
            topple(&mut world, Team::Dire);
        } else {
            let loser = if winner == Team::Radiant {
                Team::Dire
            } else {
                Team::Radiant
            };
            topple(&mut world, loser);
        }
        let events = world.advance_trusted(&[]);
        assert_eq!(world.victor(), Some(winner));
        let messages = [
            ServerMsg::MatchStart {
                info: config(MID_MAP).info(),
            },
            ServerMsg::Snapshot {
                view: world.view_full(),
            },
            ServerMsg::Events {
                tick: world.tick,
                events: events.into_iter().map(|event| event.kind()).collect(),
            },
            ServerMsg::MatchOver {
                winner: world.victor().expect("completed tick"),
                stats: world.match_stats(),
            },
        ];

        for message in messages {
            let frame = encode_frame_to_vec(&message).expect("native frame encodes");
            let decoded = decode_payload::<ServerMsg>(&frame[4..]).expect("native frame decodes");
            assert_eq!(decoded, message);
            let record = ReplayRecord::Msg(message);
            let frame = encode_frame_to_vec(&record).expect("replay frame encodes");
            assert_eq!(
                decode_payload::<ReplayRecord>(&frame[4..]).expect("replay frame decodes"),
                record
            );
        }
    }
}

#[test]
fn match_info_and_replay_meta_record_effective_rule_overrides() {
    let mut cfg = config(MID_MAP);
    cfg.death_limit_override = Some(10);
    cfg.fixed_respawn_override = Some(300);
    let info = cfg.info();
    assert_eq!(info.rules.death_limit, 10);
    assert_eq!(info.rules.fixed_respawn_ticks, Some(300));

    let mut recorder = bota_replay::meta::Recorder::new();
    recorder.start(&info);
    let buf = recorder.finish();
    let meta = bota_replay::meta::decode(&buf).expect("decode replay meta");
    let rules = meta
        .records
        .iter()
        .find_map(|record| match record {
            bota_replay::meta::MetaRecord::MatchRules(rules) => Some(rules),
            _ => None,
        })
        .expect("MatchRules record written");
    assert_eq!(rules.death_limit, 10);
    assert_eq!(rules.fixed_respawn_ticks, Some(300));
}

#[test]
fn check_match_rules_rejects_out_of_range_death_limit_respawn_and_pregame() {
    let base = bota_core::rules_for(MapId(0), bota_proto::RulePreset::SoloMid);
    assert!(crate::game::check_match_rules(MapId(0), base, false).is_ok());

    let mut zero_pregame = base;
    zero_pregame.pregame_ticks = 0;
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
        bad.fixed_respawn_ticks = Some(bad_respawn);
        let err = crate::game::check_match_rules(MapId(0), bad, false)
            .expect_err("out-of-range fixed_respawn_ticks must be refused");
        let text = err.to_string();
        assert!(
            text.contains(&bad_respawn.to_string())
                && text.contains(&crate::game::MAX_FIXED_RESPAWN_OVERRIDE.to_string()),
            "error must print value and limit: {text}"
        );
    }

    for bad_pregame in [bota_core::rules::MAX_PREGAME_TICKS + 1, u32::MAX] {
        let mut bad = base;
        bad.pregame_ticks = bad_pregame;
        let err = crate::game::check_match_rules(MapId(0), bad, false)
            .expect_err("out-of-range pregame_ticks must be refused");
        let text = err.to_string();
        assert!(
            text.contains(&bad_pregame.to_string())
                && text.contains(&bota_core::rules::MAX_PREGAME_TICKS.to_string()),
            "error must print value and limit: {text}"
        );
    }
}
