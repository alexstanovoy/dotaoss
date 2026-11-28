//! Dota 7.41f's attack classes: what share of a swing reaches each kind of
//! target, swung for real.

use bota_core::{
    HERO, MEGA_MELEE_CREEP, MELEE_CREEP, NeutralKind, RANGED_CREEP, SHADOW_FIEND, SIEGE_CREEP,
    SUPER_MELEE_CREEP, TOWERS, UnitDef,
};

use crate::game::World;
use bota_proto::{Attributes, Team, UnitKind, Vec2};

use super::support::*;

/// A target of a kind that bears no armor and never falls to one swing.
const fn dummy(kind: UnitKind) -> UnitDef {
    UnitDef {
        kind,
        attributes: Attributes::ZERO,
        primary: None,
        max_hp: 9_000,
        damage: 0,
        armor: 0,
        move_speed: 0,
        ..MELEE_CREEP
    }
}

/// A hero's body that attacks from range, so that no block of its own takes anything off.
const HERO_DUMMY: UnitDef = UnitDef {
    projectile_speed: Some(900),
    ..dummy(UnitKind::Hero)
};
const CREEP_DUMMY: UnitDef = dummy(UnitKind::CreepMelee);
const SIEGE_DUMMY: UnitDef = dummy(UnitKind::CreepSiege);
const TOWER_DUMMY: UnitDef = dummy(UnitKind::Tower);
const NEUTRAL_DUMMY: UnitDef = dummy(UnitKind::CreepNeutral);

/// An attacker of a kind whose every swing is worth the same.
const fn steady(def: &UnitDef) -> UnitDef {
    UnitDef {
        damage_spread: 0,
        ..*def
    }
}

const MELEE: UnitDef = steady(&MELEE_CREEP);
const RANGED: UnitDef = steady(&RANGED_CREEP);
const SIEGE: UnitDef = steady(&SIEGE_CREEP);
const KOBOLD: UnitDef = steady(NeutralKind::Kobold.def());
const TOWER: UnitDef = steady(&TOWERS[0]);

/// What one swing of `attacker` takes off a dummy of each kind, against
/// what the swing is worth.
fn swing_at(attacker: &'static UnitDef, target: &'static UnitDef) -> (i32, i32) {
    let mut world = World::new();
    let from = world.spawn_unit(attacker, Team::Radiant, Vec2::from_ints(5000, 5000));
    let on = world.spawn_unit(target, Team::Dire, Vec2::from_ints(5110, 5000));
    world.settle();
    world.fill_pools(on);
    let worth = world.stats.get(from).expect("settled").damage;
    (one_swing_takes(&mut world, from, on), worth)
}

#[test]
fn every_attack_class_lands_its_share_on_every_kind() {
    // Percent of a swing that lands on: hero, creep, siege creep, tower,
    // neutral. Liquipedia, Attack Damage: Runty 0.75 to heroes and 0.7 to
    // Reinforced; Piercing 0.5, 1.5 and 0.35; Reinforced 2.5 to Reinforced;
    // a hero 0.5 to Reinforced; a unit of no class (a Kobold outside a camp's books) full
    // damage everywhere.
    let table: [(&'static UnitDef, [i32; 5]); 6] = [
        (&MELEE, [75, 100, 70, 70, 100]),
        (&RANGED, [50, 150, 35, 35, 150]),
        (&SIEGE, [100, 100, 250, 250, 100]),
        (&TOWER, [100, 100, 250, 250, 100]),
        (&HERO, [100, 100, 50, 50, 100]),
        (&KOBOLD, [100, 100, 100, 100, 100]),
    ];
    let targets = [
        &HERO_DUMMY,
        &CREEP_DUMMY,
        &SIEGE_DUMMY,
        &TOWER_DUMMY,
        &NEUTRAL_DUMMY,
    ];
    for (attacker, shares) in table {
        for (target, pct) in targets.into_iter().zip(shares) {
            let (taken, worth) = swing_at(attacker, target);
            let scaled = worth * pct;
            let expected = if bota_core::kind_def(target.kind).structure {
                (scaled + 99) / 100
            } else {
                scaled / 100
            };
            assert_eq!(
                taken, expected,
                "{:?} at {:?}: {pct} % of {worth}",
                attacker.kind, target.kind
            );
        }
    }
}

/// What one swing of `attacker` takes off `target` where Roshan may be attacked: from inside
/// a pit of the map, the attacker at its middle.
fn swing_in_pit(attacker: &'static UnitDef, target: &'static UnitDef) -> (i32, i32) {
    let mut world = World::new();
    world.creeps_halted = true;
    let corners = world.map.boss_zones[0].corners;
    let count = corners.len() as i32;
    let (x, y) = corners.iter().fold((0, 0), |(x, y), corner| {
        (x + corner.x.to_int(), y + corner.y.to_int())
    });
    let middle = Vec2::from_ints(x / count, y / count);
    let from = world.spawn_unit(attacker, Team::Radiant, middle);
    let on = world.spawn_unit(target, Team::Dire, middle + Vec2::from_ints(110, 0));
    world.settle();
    world.fill_pools(on);
    let worth = world.stats.get(from).expect("settled").damage;
    (one_swing_takes(&mut world, from, on), worth)
}

#[test]
fn lane_creeps_strike_roshan_as_a_plain_body_while_he_strikes_as_a_hero() {
    // Build 6997: attacks of 100 take 100 (melee lane creep) and 150 (ranged lane creep)
    // off a Roshan of no armor, where a hero's body takes 75 and 50. His own attack keeps the
    // hero's class: half of it reaches a tower.
    const ROSHAN_DUMMY: UnitDef = dummy(UnitKind::Roshan);
    const ROSHAN: UnitDef = steady(&bota_core::ROSHAN);
    for (attacker, pct) in [(&MELEE, 100), (&RANGED, 150), (&SIEGE, 100), (&HERO, 100)] {
        let (taken, worth) = swing_in_pit(attacker, &ROSHAN_DUMMY);
        assert_eq!(taken, worth * pct / 100, "{:?} at Roshan", attacker.kind);
    }
    for (target, pct) in [(&HERO_DUMMY, 100), (&CREEP_DUMMY, 100), (&TOWER_DUMMY, 50)] {
        let (taken, worth) = swing_in_pit(&ROSHAN, target);
        assert_eq!(
            taken,
            (worth * pct + 99) / 100,
            "Roshan at {:?}",
            target.kind
        );
    }
}

#[test]
fn every_swing_draws_its_damage_evenly_from_the_range() {
    // Liquipedia, Attack Damage: "every time an attack is issued, a random
    // value between the minimum and maximum is chosen". A melee creep swings
    // 19 to 23; Shadow Fiend 16 to 22 base, and his 25 agility on top.
    for (attacker, low, high) in [(&MELEE_CREEP, 19, 23), (&SHADOW_FIEND, 41, 47)] {
        // In a corner of the plain map, where no wave ever walks by.
        let mut world = World::new();
        let from = world.spawn_unit(attacker, Team::Radiant, Vec2::from_ints(1500, 1500));
        let on = world.spawn_unit(&CREEP_DUMMY, Team::Dire, Vec2::from_ints(1610, 1500));
        world.settle();
        let swings = 300;
        let taken: Vec<i32> = (0..swings)
            .map(|_| {
                world.fill_pools(on);
                one_swing_takes(&mut world, from, on)
            })
            .collect();
        let label = format!("{:?}", attacker.kind);
        assert_eq!(taken.iter().min(), Some(&low), "{label}: the least");
        assert_eq!(taken.iter().max(), Some(&high), "{label}: the most");
        let mean_x10 = taken.iter().sum::<i32>() * 10 / swings;
        assert!(
            (mean_x10 - (low + high) * 5).abs() <= 3,
            "{label}: mean {mean_x10} tenths"
        );
    }
}

#[test]
fn the_view_tells_the_range_every_swing_really_draws_from() {
    // A hero, a lane creep, a super one, a mega one (a fixed hit) and a tower.
    let attackers: [&'static UnitDef; 5] = [
        &SHADOW_FIEND,
        &MELEE_CREEP,
        &SUPER_MELEE_CREEP,
        &MEGA_MELEE_CREEP,
        &TOWERS[0],
    ];
    for attacker in attackers {
        let mut world = World::new();
        let from = world.spawn_unit(attacker, Team::Radiant, Vec2::from_ints(1500, 1500));
        let on = world.spawn_unit(&CREEP_DUMMY, Team::Dire, Vec2::from_ints(1610, 1500));
        world.settle();
        let unit = world
            .view_full()
            .units
            .into_iter()
            .find(|unit| unit.id == crate::game::wire_id(from))
            .expect("the attacker is in the view");
        let taken: Vec<i32> = (0..200)
            .map(|_| {
                world.fill_pools(on);
                one_swing_takes(&mut world, from, on)
            })
            .collect();
        let label = format!("{:?}", attacker.kind);
        assert_eq!(
            taken.iter().min(),
            Some(&unit.attack_damage_min),
            "{label}: the least"
        );
        assert_eq!(
            taken.iter().max(),
            Some(&unit.attack_damage_max),
            "{label}: the most"
        );
        assert_eq!(
            unit.attack_damage,
            (unit.attack_damage_min + unit.attack_damage_max) / 2,
            "{label}: the middle"
        );
    }
}

/// A copy of `def` whose every swing is worth 100, as the summons of build 6997's probes.
const fn worth_100(def: &UnitDef) -> UnitDef {
    UnitDef {
        damage: 100,
        damage_spread: 0,
        ..*def
    }
}

const TREANT_100: UnitDef = worth_100(&bota_core::heroes::furion::TREANT_UNIT);
const SKELETON_100: UnitDef = worth_100(&bota_core::heroes::wraith_king::SKELETON_WARRIOR_UNIT);
const GOLEM_100: UnitDef = worth_100(&bota_core::WARLOCK_GOLEM_UNITS[0]);
const KOBOLD_100: UnitDef = worth_100(NeutralKind::Kobold.def());
const MELEE_100: UnitDef = worth_100(&MELEE_CREEP);

/// A summoner standing in a corner of the map, sat in a seat or of no player.
fn summoner(world: &mut World, seated: bool) -> crate::game::Entity {
    let at = Vec2::from_ints(4800, 5000);
    if seated {
        seated_hero(world, at, bota_proto::HeroId::FURION)
    } else {
        world.spawn_unit(&HERO, Team::Radiant, at)
    }
}

/// A timed summon of `ability` by a fresh summoner, beside a tower dummy of the other side.
fn summon_beside_tower(
    def: &'static UnitDef,
    ability: bota_proto::AbilityId,
    seated: bool,
) -> (World, crate::game::Entity, crate::game::Entity) {
    let mut world = World::new();
    world.creeps_halted = true;
    let by = summoner(&mut world, seated);
    let unit =
        world.spawn_timed_summon(by, ability, def, Vec2::from_ints(5000, 5000), 3000, None, 8);
    if ability == bota_proto::AbilityId::BONE_GUARD {
        world.put_modifier(
            unit,
            crate::game::Modifier::new(
                bota_core::ModifierKind::BoneGuardSummon {
                    can_respawn: false,
                    respawn_ticks: 0,
                    bonus_hero_dmg_pct: 0,
                },
                Some(by),
                Some(bota_proto::Inflictor::Ability(ability)),
                None,
            ),
        );
    }
    let tower = world.spawn_unit(&TOWER_DUMMY, Team::Dire, Vec2::from_ints(5110, 5000));
    world.settle();
    world.fill_pools(tower);
    (world, unit, tower)
}

#[test]
fn summons_strike_towers_with_the_shares_build_6997_gives_them() {
    // Build 6997, attacks of 100 at a tower of no armor: 60 by a player's Treant, 70 by a
    // Treant of no player and by a Warlock Golem, 39 (60% of the summon share, then the
    // skeleton's 65%) by a player's Bone Guard skeleton.
    use bota_proto::AbilityId;
    let cases = [
        (&TREANT_100, AbilityId::FORCE_OF_NATURE, true, 60),
        (&TREANT_100, AbilityId::FORCE_OF_NATURE, false, 70),
        (&SKELETON_100, AbilityId::BONE_GUARD, true, 39),
        (&GOLEM_100, AbilityId::CHAOTIC_OFFERING, true, 70),
    ];
    for (def, ability, seated, expected) in cases {
        let (mut world, unit, tower) = summon_beside_tower(def, ability, seated);
        let taken = one_swing_takes(&mut world, unit, tower);
        assert_eq!(
            taken, expected,
            "{ability:?} summoned by a seated hero: {seated}"
        );
    }
}

#[test]
fn a_kobold_strikes_a_tower_with_the_jungles_share_wild_or_dominated() {
    // Build 6997: an attack of 100 by a neutral Kobold or by one a player dominated takes 70
    // off a tower of no armor.
    for dominated in [false, true] {
        let mut world = World::new();
        world.creeps_halted = true;
        let kobold = world.spawn_unit(&KOBOLD_100, Team::Radiant, Vec2::from_ints(5000, 5000));
        world.neutral.insert(kobold, NeutralKind::Kobold);
        if dominated {
            world.owner.insert(kobold, bota_proto::SlotId(0));
        }
        let tower = world.spawn_unit(&TOWER_DUMMY, Team::Dire, Vec2::from_ints(5110, 5000));
        world.settle();
        world.fill_pools(tower);
        assert_eq!(
            one_swing_takes(&mut world, kobold, tower),
            70,
            "dominated: {dominated}"
        );
    }
}

#[test]
fn a_warlock_golem_takes_a_lane_creeps_attack_as_a_hero_does() {
    // Build 6997: an attack of 100 by a melee lane creep takes 75 off a Golem of no armor.
    const GOLEM_DUMMY: UnitDef = UnitDef {
        armor: 0,
        damage: 0,
        ..GOLEM_100
    };
    let mut world = World::new();
    world.creeps_halted = true;
    let warlock = summoner(&mut world, true);
    let golem = world.spawn_timed_summon(
        warlock,
        bota_proto::AbilityId::CHAOTIC_OFFERING,
        &GOLEM_DUMMY,
        Vec2::from_ints(5110, 5000),
        3000,
        None,
        8,
    );
    let creep = world.spawn_unit(&MELEE_100, Team::Dire, Vec2::from_ints(5000, 5000));
    world.settle();
    world.fill_pools(golem);
    assert_eq!(one_swing_takes(&mut world, creep, golem), 75);
}
