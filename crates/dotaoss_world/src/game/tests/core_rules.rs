//! The rule functions in `dotaoss_core` that a client reads but the server never
//! calls, set against a world that plays by its own code.

use crate::kits::RubickCuriosityKit as _;
use dotaoss_core::{
    HEROES, aim_ticks, attributes_at_level, base_damage_least, facing_gap, facing_towards,
    heading_of, lane_creep_def, latest_wave, map_of, point_along, rules, tower_tier_at, wave_at,
};
use dotaoss_proto::{Angle, Fixed, MapId, Team, UnitKind, Vec2};

use crate::game::{Level, UnitOrder, World};

use super::support::*;
use dotaoss_core::heroes::earth_spirit::data::EARTH_SPIRIT_STONE_CALLER_V;
use dotaoss_core::heroes::jakiro::data::JAKIRO_DOUBLE_TROUBLE_V;
use dotaoss_core::heroes::kez::data::KEZ_SWITCH_WEAPONS_V;
use dotaoss_core::heroes::void_spirit::data::VOID_SPIRIT_INTRINSIC_EDGE_V;

#[test]
fn a_heros_view_shows_the_attributes_and_least_damage_the_core_computes_for_its_level() {
    for (index, hero_def) in HEROES.iter().enumerate() {
        let id = dotaoss_proto::HeroId(index as u16);
        let mut world = World::new(&crate::KITS);
        let hero = seated_hero(&mut world, Vec2::from_ints(5000, 5000), id);
        for level in 1..=rules::HERO_MAX_LEVEL {
            world.level.insert(hero, Level(level));
            // The room a level adds to a pool of charges recharges over time; these are the numbers
            // of a full one.
            world.clear_ability_charges(hero);
            world.ensure_stats(hero);
            world.fill_pools(hero);
            world.step();
            if matches!(
                id,
                dotaoss_proto::HeroId::LUNA | dotaoss_proto::HeroId::DROW_RANGER
            ) {
                // The aura takes effect on the next stat refresh.
                world.step();
            }
            let shown = shown(&world, None, hero);
            let mut expected_attributes = attributes_at_level(hero_def.unit, level);
            let least_damage = base_damage_least(hero_def.unit, level);
            let mut innate_bonus = match id {
                dotaoss_proto::HeroId::SVEN => {
                    dotaoss_core::wrath_of_god_damage(shown.attributes.strength, level)
                }
                dotaoss_proto::HeroId::LUNA => 2 * i32::from(level),
                dotaoss_proto::HeroId::URSA => shown.hp * 175 / 10_000,
                dotaoss_proto::HeroId::EARTH_SPIRIT => stone_caller_bonus(level, least_damage),
                dotaoss_proto::HeroId::KEZ => katana_damage(shown.attributes.agility, least_damage),
                dotaoss_proto::HeroId::JAKIRO => -double_trouble_cut(level, least_damage),
                dotaoss_proto::HeroId::RUBICK => curiosity_damage(&world, hero),
                dotaoss_proto::HeroId::VOID_SPIRIT => {
                    let data = &VOID_SPIRIT_INTRINSIC_EDGE_V;
                    let pct = data.damage_stat_bonus_pct.first().int();
                    dotaoss_core::scaled_primary_damage(
                        shown.attributes,
                        hero_def.unit.primary,
                        100 + pct,
                    ) - dotaoss_core::primary_damage(shown.attributes, hero_def.unit.primary)
                }
                _ => 0,
            };
            if id == dotaoss_proto::HeroId::AXE {
                let bonus_str = dotaoss_core::one_man_army_strength(shown.armor);
                let old_str = expected_attributes.strength;
                expected_attributes.strength += bonus_str;
                innate_bonus += expected_attributes.strength.to_int() - old_str.to_int();
            }
            if id == dotaoss_proto::HeroId::DROW_RANGER {
                // Precision Aura: (10 + level)% of her agility, kept to the last fixed-point bit
                // (Dota 7.42a: 26.64 agility at level one, new_red_dotaoss_bugs.rs).
                let old_agi = expected_attributes.agility;
                let pct = i64::from(10 + i32::from(level));
                expected_attributes.agility += Fixed {
                    raw: (i64::from(old_agi.raw) * pct / 100) as i32,
                };
                innate_bonus += dotaoss_core::whole_points(expected_attributes.agility)
                    - dotaoss_core::whole_points(old_agi);
            }
            assert_eq!(
                shown.attributes, expected_attributes,
                "{} at level {level}",
                hero_def.key
            );
            assert_eq!(
                shown.attack_damage_min,
                least_damage + innate_bonus,
                "{} at level {level}",
                hero_def.key
            );
        }
    }
}

/// Curiosity's stacks of the hero's level add base damage.
fn curiosity_damage(world: &World, hero: crate::engine::Entity) -> i32 {
    let stacks = world.curiosity_stacks(hero);
    crate::game::systems::curiosity_bonuses(stacks, world.abilities.get(hero)).0
}

/// A Kez spawns in the Katana discipline: a share of his Agility is base damage, and until he
/// attacks he has the bonus of a swap to it on all his damage. Both shares round up (measured on
/// build 7029).
fn katana_damage(agility: Fixed, least_damage: i32) -> i32 {
    let data = &KEZ_SWITCH_WEAPONS_V;
    let share = |of: Fixed, pct: i32| {
        let whole = 100 * i64::from(Fixed::ONE.raw);
        ((i64::from(of.raw) * i64::from(pct) + whole - 1) / whole) as i32
    };
    let base = share(agility, data.katana_agility_bonus_base_damage.first().int());
    let part = agility - Fixed::from_int(agility.to_int());
    let armed = Fixed::from_int(least_damage + base) + part;
    base + share(armed, data.katana_swap_bonus_damage.first().int())
}

/// Jakiro's two heads share his attack: Double Trouble takes so much of what each of them deals,
/// less with every level.
fn double_trouble_cut(level: u8, least_damage: i32) -> i32 {
    let reduction = JAKIRO_DOUBLE_TROUBLE_V
        .attack_damage_reduction
        .held_at_hero_level(0, level, |_| false)
        .int();
    least_damage - least_damage * (100 - reduction) / 100
}

fn stone_caller_bonus(level: u8, least_damage: i32) -> i32 {
    let data = &EARTH_SPIRIT_STONE_CALLER_V;
    let full_charges = data.ability_charges.first().int() + i32::from(level / 5);
    let percent_per_charge = data.attack_damage_per_stone.first().int();
    least_damage * full_charges * percent_per_charge / 100
}

#[test]
fn a_body_faces_its_target_in_the_ticks_aim_ticks_counts() {
    let at = Vec2::from_ints(5000, 5000);
    for brads in [0u16, 1_000, 5_000, 16_384, 32_768, 50_000, 65_000] {
        let mut world = World::new(&crate::KITS);
        let hero = hero_at(&mut world, at);
        let target = world.spawn_unit(
            &dotaoss_core::MELEE_CREEP,
            Team::Dire,
            point_along(at, at + heading_of(Angle { brads }), Fixed::from_int(120)),
        );
        world.settle();
        let wanted = facing_towards(at, world.transform.get(target).expect("stands").pos);
        let facing = world.transform.get(hero).expect("stands").facing;
        let rate = world.stats.get(hero).expect("settled").turn_rate;
        let planned = aim_ticks(facing, wanted, rate);
        world.set_order(
            hero,
            UnitOrder::Attack {
                target,
                last_seen: world.transform.get(target).expect("stands").pos,
            },
        );
        let mut turned = 0;
        while facing_gap(world.transform.get(hero).expect("stands").facing, wanted)
            > rules::ATTACK_ANGLE_BRADS
        {
            world.step();
            turned += 1;
            assert!(turned <= 40, "it never turns, at {brads}");
        }
        assert_eq!(turned, planned, "{brads} brads");
    }
}

#[test]
fn the_tower_of_a_team_at_a_position_has_the_tier_the_core_names() {
    let map = map_of(MapId(0));
    let world = World::on_map(&crate::KITS, map);
    let mut towers = 0;
    for entity in world.entities.iter() {
        if world.kind.get(entity) != Some(&UnitKind::Tower) {
            continue;
        }
        let team = *world.team.get(entity).expect("has a side");
        let pos = world.transform.get(entity).expect("stands").pos;
        let tier = world.tier.get(entity).expect("has a tier").0;
        assert_eq!(tower_tier_at(map, team, pos), Some(tier));
        let other = if team == Team::Radiant {
            Team::Dire
        } else {
            Team::Radiant
        };
        assert_eq!(tower_tier_at(map, other, pos), None, "not the other side's");
        assert_eq!(
            tower_tier_at(map, team, pos + Vec2::from_ints(1, 0)),
            None,
            "only exactly at the tower"
        );
        towers += 1;
    }
    assert_eq!(towers, map.radiant_towers.len() + map.dire_towers.len());
}

#[test]
fn every_wave_has_the_number_upgrades_and_bodies_the_core_names() {
    let map = map_of(MapId(1));
    let mut world = World::on_map(&crate::KITS, map);
    let schedule = world.schedule();
    assert_eq!(latest_wave(0, schedule), None);
    let last = schedule.first_wave() + 15 * rules::WAVE_PERIOD_TICKS;
    let mut known = Vec::new();
    let mut waves = 0;
    let mut last_upgrades = 0;
    while world.tick < last + 2 {
        world.step();
        if wave_at(world.tick, schedule).is_some() {
            waves += 1;
        }
        assert_eq!(
            latest_wave(world.tick, schedule),
            (waves > 0).then_some(waves)
        );
        for creep in world
            .entities
            .iter()
            .filter(|e| world.march.get(*e).is_some())
        {
            if known.contains(&creep) {
                continue;
            }
            known.push(creep);
            let upgrades = world.upgrades.get(creep).map_or(0, |up| up.0);
            // Dota upgrades the lane creeps every 7.5 minutes: fifteen waves of 30 seconds.
            assert_eq!(upgrades, (waves - 1) / 15, "wave {waves}");
            last_upgrades = last_upgrades.max(upgrades);
            let kind = *world.kind.get(creep).expect("has a kind");
            let def = lane_creep_def(kind).expect("a lane creep");
            assert!(
                world.def.get(creep).expect("has a body").0 == def,
                "{kind:?} of wave {waves}"
            );
        }
    }
    assert_eq!(waves, 16);
    assert_eq!(
        last_upgrades, 1,
        "the sixteenth wave carries the first upgrade"
    );
}

#[test]
fn patch_742a_cooldowns_and_mana_costs_reach_the_server() {
    use dotaoss_proto::{AbilityId as Ab, HeroId as Hero};

    let check = |hero, ability, ranks: &[(u8, u32)]| {
        let mut world = World::new(&crate::KITS);
        let unit = seated_hero(&mut world, Vec2::from_ints(5000, 5000), hero);
        for &(rank, seconds) in ranks {
            assert_eq!(
                world.ability_cooldown(unit, ability, rank),
                seconds * rules::TICKS_PER_SECOND,
                "{ability:?} rank {rank}",
            );
        }
    };
    check(Hero::GYROCOPTER, Ab::FLAK_CANNON, &[(1, 24)]);
    check(
        Hero::RIKI,
        Ab::SMOKE_SCREEN,
        &[(1, 16), (2, 15), (3, 14), (4, 13)],
    );
    check(Hero::NECROPHOS, Ab::REAPERS_SCYTHE, &[(1, 95)]);
    check(
        Hero::SHADOW_SHAMAN,
        Ab::SHACKLES,
        &[(1, 15), (2, 14), (3, 13), (4, 12)],
    );
    check(
        Hero::ABADDON,
        Ab::APHOTIC_SHIELD,
        &[(1, 13), (2, 11), (3, 9), (4, 7)],
    );

    let mut world = World::new(&crate::KITS);
    let king = seated_hero(&mut world, Vec2::from_ints(5000, 5000), Hero::WRAITH_KING);
    for (rank, cost) in [(1, 70), (2, 85), (3, 100), (4, 115)] {
        assert_eq!(world.ability_mana_cost(king, Ab::BONE_GUARD, rank), cost);
    }
    let juggernaut = seated_hero(&mut world, Vec2::from_ints(5000, 5000), Hero::JUGGERNAUT);
    assert_eq!(
        world.ability_mana_cost(juggernaut, Ab::HEALING_WARD, 1),
        110
    );
}

#[test]
fn patch_742a_wraith_king_and_omniknight_gain_one_and_a_half_agility() {
    for id in [
        dotaoss_proto::HeroId::WRAITH_KING,
        dotaoss_proto::HeroId::OMNIKNIGHT,
    ] {
        let mut world = World::new(&crate::KITS);
        let hero = seated_hero(&mut world, Vec2::from_ints(5000, 5000), id);
        world.step();
        let before = shown(&world, None, hero).attributes.agility;
        world.level.insert(hero, Level(2));
        world.step();
        assert_eq!(
            shown(&world, None, hero).attributes.agility - before,
            Fixed::from_ratio(3, 2)
        );
    }
}

#[test]
fn backdoor_protection_reduces_non_attack_illusion_damage_and_ignores_hp_removal() {
    use dotaoss_core::{DOTA_ID, ModifierKind, rules};
    use dotaoss_proto::{
        DamageKind, HeroId, ItemId, ItemSlot, Order, SlotId, Target, Team, UnitKind,
    };

    let mut cfg = super::support::config_on(DOTA_ID);
    cfg.cheats = true;
    cfg.picks = vec![
        dotaoss_proto::Pick {
            slot: SlotId::of::<0>(),
            team: Team::Radiant,
            hero: HeroId::AXE,
        },
        dotaoss_proto::Pick {
            slot: SlotId::of::<1>(),
            team: Team::Dire,
            hero: HeroId::SVEN,
        },
    ];
    let mut world = World::for_match(&crate::KITS, &cfg, cfg.rng());
    world.all_vision = true;
    let axe = world.seats[0].unit.expect("axe");
    world.transform.get_mut(axe).unwrap().pos = Vec2::from_ints(8000, 5000);
    super::support::give_item(&mut world, axe, SlotId::of::<0>(), ItemId::MANTA);
    super::support::seat_order(
        &mut world,
        Order::Use {
            slot: ItemSlot::of::<0>(),
            target: Target::None,
        },
    );
    super::support::run(&mut world, 10);
    let illu = world
        .entities
        .iter()
        .find(|&e| {
            world.illusion.get(e).is_some()
                && world.team.get(e) == Some(&Team::Radiant)
                && world.alive(e)
        })
        .expect("Radiant Manta illusion exists");

    let t2 = world
        .entities
        .iter()
        .find(|&e| {
            world.kind.get(e) == Some(&UnitKind::Tower)
                && world.team.get(e) == Some(&Team::Dire)
                && world.tier.get(e) == Some(&crate::game::Tier(2))
        })
        .expect("Dire T2 tower");
    let t2_lane = world.lane.get(t2).copied();
    let t1 = world
        .entities
        .iter()
        .find(|&e| {
            world.kind.get(e) == Some(&UnitKind::Tower)
                && world.team.get(e) == Some(&Team::Dire)
                && world.tier.get(e) == Some(&crate::game::Tier(1))
                && world.lane.get(e).copied() == t2_lane
        })
        .expect("matching Dire T1");
    let mut ev = Vec::new();
    world.bury(vec![(t1, None)], &mut ev);
    super::support::run(&mut world, 3);
    assert!(
        world
            .modifiers
            .get(t2)
            .is_some_and(|m| m.iter().any(|x| x.kind == ModifierKind::BackdoorProtection)),
        "Dire T2 has active Backdoor Protection"
    );

    // 1. HP Removal damage must not add to backdoor owed healing.
    let mut removal_hit = crate::game::Hit::spell_damage(
        Some(axe),
        dotaoss_core::Credit::World,
        t2,
        200,
        DamageKind::Pure,
    )
    .at_share(rules::NOMINAL_BP);
    removal_hit.removal = true;
    world.hits.push_back(removal_hit);
    world.step();
    assert_eq!(
        world.backdoor.get(t2).map_or(Fixed::ZERO, |b| b.owed),
        Fixed::ZERO,
        "HP Removal damage must not add to backdoor owed healing"
    );

    // 2. Non-attack illusion Pure damage is reduced by 75% (25% dealt: ~50 from 200).
    let hp_before = world.health.get(t2).unwrap().hp.to_int();
    world.hits.push_back(
        crate::game::Hit::spell_damage(
            Some(illu),
            dotaoss_core::Credit::World,
            t2,
            200,
            DamageKind::Pure,
        )
        .at_share(rules::NOMINAL_BP),
    );
    world.step();
    let dealt = hp_before - world.health.get(t2).unwrap().hp.to_int();
    assert!(
        (1..=55).contains(&dealt),
        "Backdoor Protection must cut non-attack illusion Pure damage by 75%, got {dealt}"
    );
}
