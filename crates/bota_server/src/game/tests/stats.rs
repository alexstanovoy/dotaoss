//! Pools, regeneration, and the stats worked out every tick.

use bota_core::{
    FLAGBEARER_CREEP, HERO, ITEMS, MEGA_MELEE_CREEP, MEGA_RANGED_CREEP, MELEE_CREEP, ModifierKind,
    RANGED_CREEP, SUPER_MELEE_CREEP, SUPER_RANGED_CREEP, UnitDef, attack_gain, map_of, rules,
};

use crate::game::{Def, Health, Level, Mana, Modifier, Stats, UnitOrder, Upgrades, World};
use bota_proto::{DamageKind, Fixed, Inflictor, ItemId, MapId, Team, UnitKind, Vec2};

use super::support::*;

#[path = "fixtures/creep_bounty_fixture.rs"]
mod creep_bounty_fixture;
use self::creep_bounty_fixture::creep_bounty_cases;

/// A pool a tick regenerates.
#[derive(Clone, Copy, Debug)]
enum Pool {
    Health,
    Mana,
}

/// Regeneration cases: the pool, its rate a tick (none for a body with no
/// stats), where it starts, the ticks run, and where it stands after.
const REGENERATION: [(Pool, Option<Fixed>, i32, u32, i32); 8] = [
    (Pool::Health, Some(Fixed::from_int(3)), 10, 1, 13),
    (Pool::Health, Some(Fixed::from_int(3)), 10, 11, 20),
    (Pool::Health, Some(Fixed::from_ratio(1, 4)), 10, 3, 10),
    (Pool::Health, Some(Fixed::from_ratio(1, 4)), 10, 4, 11),
    (Pool::Health, Some(Fixed::from_ratio(1, 4)), 10, 8, 12),
    (Pool::Mana, Some(Fixed::from_ratio(1, 2)), 0, 2, 1),
    (Pool::Health, Some(Fixed::from_int(3)), 0, 1, 0),
    (Pool::Health, None, 10, 1, 10),
];

#[test]
fn a_pool_regenerates_in_whole_points_up_to_its_maximum_and_not_once_empty() {
    for (pool, rate, start, ticks, expected) in REGENERATION {
        let mut world = World::new();
        let body = world.spawn();
        match pool {
            Pool::Health => {
                world.health.insert(body, health(start));
            }
            Pool::Mana => {
                world.mana.insert(body, Mana::new(Fixed::from_int(start)));
            }
        }
        if let Some(rate) = rate {
            let (hp_regen, mana_regen) = match pool {
                Pool::Health => (rate, Fixed::ZERO),
                Pool::Mana => (Fixed::ZERO, rate),
            };
            world.stats.insert(
                body,
                Stats {
                    hp_regen,
                    mana_regen,
                    ..stats()
                },
            );
        }
        run(&mut world, ticks);
        let left = match pool {
            Pool::Health => world.health.get(body).map(|h| h.hp.to_int()),
            Pool::Mana => world.mana.get(body).map(|m| m.mana.to_int()),
        };
        assert_eq!(
            left,
            Some(expected),
            "{pool:?} from {start} at {rate:?} a tick for {ticks} ticks"
        );
    }
}

#[test]
fn a_pool_stands_up_full_and_is_only_capped_after() {
    let mut world = World::new();
    let creep = plain_creep(&mut world);
    let full = Fixed::from_int(rules::MELEE_CREEP_HP);
    world.step();
    assert_eq!(
        world.health.get(creep).map(|h| h.hp),
        Some(full),
        "with no stats behind it, it has just been stood up"
    );
    world.health.insert(creep, health(100));
    world.step();
    assert_eq!(
        world.health.get(creep).map(|h| h.hp),
        Some(Fixed::from_int(100) + rules::MELEE_CREEP_HP_REGEN),
        "what it has left is left alone but for its own mending"
    );
    world.health.insert(
        creep,
        Health {
            hp: full + Fixed::from_int(400),
        },
    );
    world.step();
    assert_eq!(
        world.health.get(creep).map(|h| h.hp),
        Some(full),
        "and never more than the maximum"
    );
}

#[test]
fn a_wave_coming_out_does_not_mend_what_already_stands() {
    let map = map_of(MapId(1));
    let mut world = World::on_map(map);
    let hurt = world
        .entities
        .iter()
        .find(|e| world.kind.get(*e) == Some(&UnitKind::Tower))
        .expect("the map has towers");
    world.health.insert(hurt, health(100));
    while world.tick <= world.schedule().first_wave() {
        world.step();
    }
    assert!(
        world.entities.iter().any(|e| world.march.get(e).is_some()),
        "a wave came out"
    );
    assert_eq!(
        world.health.get(hurt).map(|h| h.hp),
        Some(Fixed::from_int(100)),
        "the tower is no better off for it"
    );
}

#[test]
fn upgrades_raise_a_creep_and_carry_its_health_with_them() {
    let mut world = World::new();
    let creep = plain_creep(&mut world);
    world.health.insert(creep, health(rules::MELEE_CREEP_HP));
    world.step();
    let full = world.health.get(creep).expect("alive").hp;
    world.upgrades.insert(creep, Upgrades(3));
    world.step();
    let stats = world.stats.get(creep).expect("worked out this tick");
    assert_eq!(
        stats.max_hp,
        Fixed::from_int(rules::MELEE_CREEP_HP + 3 * rules::MELEE_UPGRADE_HP)
    );
    assert_eq!(stats.damage, rules::MELEE_CREEP_ATTACK_DAMAGE + 3);
    assert_eq!(
        world.health.get(creep).map(|h| h.hp),
        Some(full + Fixed::from_int(3 * rules::MELEE_UPGRADE_HP)),
        "the health gained is the maximum gained"
    );
}

#[test]
fn a_flag_carrier_takes_the_melee_upgrades() {
    let mut world = World::new();
    let ranged = world.spawn();
    world.def.insert(ranged, Def(&RANGED_CREEP));
    world.upgrades.insert(ranged, Upgrades(3));
    let flag = world.spawn();
    world.def.insert(flag, Def(&FLAGBEARER_CREEP));
    world.upgrades.insert(flag, Upgrades(3));
    world.step();
    assert_eq!(
        world.stats.get(ranged).map(|s| s.max_hp),
        Some(Fixed::from_int(
            rules::RANGED_CREEP_HP + 3 * rules::RANGED_UPGRADE_HP
        ))
    );
    assert_eq!(
        world.stats.get(flag).map(|s| s.max_hp),
        Some(Fixed::from_int(
            rules::MELEE_CREEP_HP + 3 * rules::MELEE_UPGRADE_HP
        )),
        "a flag carrier grows as a melee creep does"
    );
}

#[test]
fn levels_raise_a_hero() {
    let mut world = World::new();
    let hero = world.spawn();
    world.def.insert(hero, Def(&HERO));
    world.level.insert(hero, Level(1));
    world.mana.insert(hero, Mana::new(Fixed::ZERO));
    world.step();
    let first = world.stats.get(hero).expect("worked out this tick").max_hp;
    assert_eq!(first, body_at(0), "level one is plain");
    world.level.insert(hero, Level(4));
    world.step();
    assert_eq!(
        world.stats.get(hero).map(|s| s.max_hp),
        Some(body_at(3)),
        "three levels past the first"
    );
}

#[test]
fn mending_adds_to_what_a_kind_regenerates() {
    let mut world = World::new();
    let creep = plain_creep(&mut world);
    let mending = ModifierKind::Mending {
        effect: bota_proto::EffectId::MENDING,
        per_tick: Fixed::from_ratio(25, 100),
        breaks: false,
    };
    put_on(&mut world, creep, mending, 5);
    world.step();
    assert_eq!(
        world.stats.get(creep).map(|s| s.hp_regen),
        Some(rules::MELEE_CREEP_HP_REGEN + Fixed::from_ratio(25, 100)),
        "on top of the half point a second a melee creep mends"
    );
}

#[test]
fn what_a_hero_carries_shows_up_in_its_stats() {
    let mut world = World::new();
    let hero = hero_at(&mut world, Vec2::from_ints(5000, 5000));
    world.step();
    let bare = world.stats.get(hero).expect("settled").damage;
    // The first item in the table that carries damage rather than charges.
    let (id, def) = ITEMS
        .iter()
        .enumerate()
        .find(|(_, d)| d.carried.damage > 0)
        .expect("some item adds damage");
    hand_item(&mut world, hero, ItemId(id as u16), def.charges);
    world.step();
    assert_eq!(
        world.stats.get(hero).map(|s| s.damage),
        Some(bare + def.carried.damage),
        "the damage it carries is added"
    );
    world.inventory.get_mut(hero).expect("has a bag").slots[0] = None;
    world.step();
    assert_eq!(
        world.stats.get(hero).map(|s| s.damage),
        Some(bare),
        "and dropping it takes the damage away, with nothing to unapply"
    );
}

#[test]
fn a_held_unit_neither_walks_nor_swings_nor_casts() {
    let (mut world, hero) = match_hero();
    let spot = an_empty_spot(&world);
    world.transform.get_mut(hero).expect("hero").pos = spot;
    let creep = world.spawn_unit(&MELEE_CREEP, Team::Dire, spot + Vec2::from_ints(100, 0));
    world.settle();
    world.step();
    let full = world.health.get(creep).expect("standing").hp;
    put_on(&mut world, hero, ModifierKind::Stunned, 60);
    let stood = world.transform.get(hero).expect("standing").pos;
    world.set_order(
        hero,
        UnitOrder::Move {
            pos: spot + Vec2::from_ints(1000, 0),
        },
    );
    run(&mut world, 40);
    assert_eq!(
        world.transform.get(hero).map(|t| t.pos),
        Some(stood),
        "held, it does not walk however it is ordered"
    );
    assert_eq!(
        world.health.get(creep).map(|h| h.hp),
        Some(full),
        "and nothing it stood beside was struck"
    );
    // Once it lifts, the order it was given all along is carried out.
    run(&mut world, 30);
    assert!(
        world.transform.get(hero).map(|t| t.pos) != Some(stood),
        "and once it lifts the hero goes where it was told"
    );
}

#[test]
fn a_slow_takes_its_share_of_the_speed() {
    let mut world = World::new();
    let creep = plain_creep(&mut world);
    world.step();
    let full = world.stats.get(creep).expect("settled").move_speed;
    put_on(&mut world, creep, ModifierKind::Slowed { pct: 25 }, 60);
    world.step();
    assert_eq!(
        world.stats.get(creep).map(|s| s.move_speed),
        Some(Fixed {
            raw: full.raw * 75 / 100
        }),
        "three quarters of what it had"
    );
}

/// Slows and hastes are summed and taken of the pace at once, as Dota sums
/// them: a quarter's slow and a Blood Grenade's leave 60%, where taking one
/// after the other left 63.75%, and a haste on top adds its share of the
/// same pace. However slowed or hastened, a unit that moves keeps within
/// Dota's limits, 100 to 550.
#[test]
fn slows_and_hastes_sum_and_a_pace_keeps_within_dota_limits() {
    let mut world = World::new();
    let creep = plain_creep(&mut world);
    world.step();
    let full = world.stats.get(creep).expect("settled").move_speed;
    let pace = |world: &World| world.stats.get(creep).expect("settled").move_speed;
    let share = |pct: i32| Fixed {
        raw: full.raw * pct / 100,
    };
    put_on(&mut world, creep, ModifierKind::Slowed { pct: 25 }, 90);
    world.put_modifier(
        creep,
        Modifier::new(
            ModifierKind::BloodGrenade { since: 0 },
            None,
            Some(Inflictor::Item(ItemId::BLOOD_GRENADE)),
            Some(90),
        ),
    );
    world.step();
    let slowed = 100 - 25 - grenade().slow_pct;
    assert_eq!(pace(&world), share(slowed), "the slows summed");
    put_on(&mut world, creep, ModifierKind::Hastened { pct: 30 }, 90);
    world.step();
    assert_eq!(pace(&world), share(slowed + 30), "a haste summed with them");

    put_on(&mut world, creep, ModifierKind::Slowed { pct: 100 }, 90);
    world.step();
    assert_eq!(
        pace(&world),
        Fixed::from_int(rules::MIN_MOVE_SPEED),
        "no slower than 100"
    );
    put_on(&mut world, creep, ModifierKind::Slowed { pct: 0 }, 90);
    put_on(&mut world, creep, ModifierKind::Hastened { pct: 300 }, 90);
    world.step();
    assert_eq!(
        pace(&world),
        Fixed::from_int(rules::MAX_MOVE_SPEED),
        "no faster than 550"
    );
}

#[test]
fn a_burn_takes_health_on_the_beat_and_may_be_told_to_leave_one() {
    let mut world = World::new();
    let creep = plain_creep(&mut world);
    world.step();
    let full = world.health.get(creep).expect("standing").hp.to_int();
    put_on(
        &mut world,
        creep,
        ModifierKind::Burning {
            amount: 5,
            kind: DamageKind::Pure,
            lethal: true,
        },
        rules::BURN_PERIOD_TICKS * 4,
    );
    run(&mut world, rules::BURN_PERIOD_TICKS * 4);
    let left = world.health.get(creep).expect("standing").hp.to_int();
    assert!(
        left <= full - 5 && left >= full - 25,
        "it burns on the beat, not every tick: {full} then {left}"
    );
    // One that may not take the last point stops one short of it.
    world.health.insert(creep, health(3));
    put_on(
        &mut world,
        creep,
        ModifierKind::Burning {
            amount: 100,
            kind: DamageKind::Pure,
            lethal: false,
        },
        rules::BURN_PERIOD_TICKS * 10,
    );
    run(&mut world, rules::BURN_PERIOD_TICKS * 10);
    assert!(world.alive(creep), "it is still standing");
    assert_eq!(
        world.health.get(creep).map(|h| h.hp.to_int()),
        Some(1),
        "on its last point"
    );
}

#[test]
fn what_a_courier_carries_is_worth_nothing_to_the_courier() {
    let mut world = World::for_match(&config(), config().rng());
    let courier = the_courier(&world);
    world.step();
    let plain = world.stats.get(courier).expect("settled").move_speed;
    hand_item(&mut world, courier, ItemId::BOOTS, 0);
    world.step();
    assert_eq!(
        world.stats.get(courier).map(|stats| stats.move_speed),
        Some(plain),
        "it carries the boots, it does not wear them"
    );
}

#[test]
fn every_attribute_pays_for_what_it_is_worth() {
    let (mut world, hero) = a_hero_with_gold(0);
    // Out of the fountain, whose mending grows with the maxima.
    world.transform.get_mut(hero).expect("hero").pos = Vec2::from_ints(5000, 5000);
    run(&mut world, rules::FOUNTAIN_HEAL_LINGER_TICKS + 1);
    let before = *world.stats.get(hero).expect("settled");
    let six = Fixed::from_int(6);
    hand_item(&mut world, hero, ItemId::BELT, 0);
    world.step();
    let with_belt = *world.stats.get(hero).expect("settled");
    assert_eq!(
        with_belt.attributes.strength - before.attributes.strength,
        six,
        "the belt is worth six points of strength"
    );
    assert_eq!(
        with_belt.max_hp - before.max_hp,
        Fixed::from_int(rules::HP_PER_STRENGTH) * six,
        "and strength is worth health"
    );
    assert_eq!(
        with_belt.hp_regen - before.hp_regen,
        rules::HP_REGEN_PER_STRENGTH * six,
        "and mending"
    );
    hand_item(&mut world, hero, ItemId::ROBE, 0);
    world.step();
    let with_robe = *world.stats.get(hero).expect("settled");
    assert_eq!(
        with_robe.max_mana - before.max_mana,
        Fixed::from_int(rules::MANA_PER_INTELLIGENCE) * six,
        "intelligence is worth mana"
    );
    hand_item(&mut world, hero, ItemId::BAND, 0);
    world.step();
    let with_band = *world.stats.get(hero).expect("settled");
    assert_eq!(
        with_band.armor - before.armor,
        Fixed::ONE,
        "agility is worth armor"
    );
    assert_eq!(
        with_band.damage - before.damage,
        6 * rules::DAMAGE_PER_PRIMARY,
        "and it is what this one pays its damage with"
    );
}

#[test]
fn attack_speed_shortens_the_wait_between_attacks() {
    let (mut world, hero) = a_hero_with_gold(0);
    let plain = *world.stats.get(hero).expect("settled");
    hand_item(&mut world, hero, ItemId::GLOVES, 0);
    world.step();
    let hasted = *world.stats.get(hero).expect("settled");
    assert_eq!(
        hasted.attack_speed,
        plain.attack_speed + Fixed::from_int(20),
        "the gloves are worth twenty"
    );
    assert_eq!(
        hasted.attack_time, plain.attack_time,
        "the cycle itself is the kind's own"
    );
    assert!(
        attack_gain(hasted.attack_speed) > attack_gain(plain.attack_speed),
        "and it runs faster for the speed"
    );
}

/// Dota pays health and mana for whole points of strength and intelligence: the game's hero
/// stat recalculation floors each (with a margin of a hundredth) before multiplying (read from
/// the game's server code; real replays of 7.41f agree). Shadow Fiend at level two holds 21.7
/// strength and 18.2 intelligence: 21 and 18 whole points pay.
#[test]
fn health_and_mana_are_paid_for_whole_points_of_strength_and_intelligence() {
    let mut world = World::new();
    let fiend = seated_hero(
        &mut world,
        Vec2::from_ints(5000, 5000),
        bota_proto::HeroId(1),
    );
    world.level.insert(fiend, Level(2));
    world.settle();
    let stats = *world.stats.get(fiend).expect("settled");
    assert_eq!(stats.attributes.strength, Fixed::from_ratio(217, 10));
    assert_eq!(stats.attributes.intelligence, Fixed::from_ratio(182, 10));
    let base = &bota_core::SHADOW_FIEND;
    assert_eq!(
        stats.max_hp,
        Fixed::from_int(base.max_hp + 21 * rules::HP_PER_STRENGTH),
        "21 whole points of strength"
    );
    assert_eq!(
        stats.max_mana,
        Fixed::from_int(base.max_mana + 18 * rules::MANA_PER_INTELLIGENCE),
        "18 whole points of intelligence"
    );
}

/// Shadow Fiend settled at the first level where his agility holds half a point or more past a
/// whole one and his strength and intelligence hold a fraction: what each derived stat pays
/// for tells a floored attribute from one taken as held.
fn fiend_holding_fractions() -> (Stats, u8) {
    let frac = |f: Fixed| f.raw & ((1 << Fixed::FRAC_BITS) - 1);
    let half = 1 << (Fixed::FRAC_BITS - 1);
    for level in 1..=30 {
        let mut world = World::new();
        let fiend = seated_hero(
            &mut world,
            Vec2::from_ints(5000, 5000),
            bota_proto::HeroId(1),
        );
        world.level.insert(fiend, Level(level));
        world.settle();
        let stats = *world.stats.get(fiend).expect("settled");
        let has = stats.attributes;
        if frac(has.agility) >= half && frac(has.strength) > 0 && frac(has.intelligence) > 0 {
            return (stats, level);
        }
    }
    panic!("no level of Shadow Fiend's holds fractions of all three attributes");
}

#[test]
fn shadow_fiends_fractional_agility_armor_preserves_whole_damage_reports() {
    use super::hero_harness::HeroTestFixture;
    use crate::game::Hit;
    use bota_proto::HeroId;

    let mut f = HeroTestFixture::new(HeroId::SHADOW_FIEND, 300);
    let before = |world: &World| world.health.get(f.hero).expect("health").hp;
    // Shadow Fiend has 0 base armor and 25 agility at level one. The physical multiplier
    // is 1 / (1 + 0.06 * 25/6) = 4/5. All three packets land as whole HP.
    for (damage, expected) in [(100, 80), (75, 60), (200, 160)] {
        let hp = before(&f.world);
        f.world.resolve_single_hit_now(Hit::spell(
            Some(f.foe),
            None,
            f.hero,
            damage,
            DamageKind::Physical,
            rules::NOMINAL_BP,
        ));
        assert_eq!(
            f.world.landed.back().expect("landed hit").reported_damage(),
            expected
        );
        assert_eq!(hp - before(&f.world), Fixed::from_int(expected));
    }
}

/// Armor, attack speed (including exact view fraction), magic resistance, and regeneration all
/// pay for fractional attributes, while attack damage pays only for whole points of the primary
/// attribute.
#[test]
fn fractional_attributes_pay_unfloored_except_primary_damage() {
    let (stats, level) = fiend_holding_fractions();
    let base = &bota_core::SHADOW_FIEND;
    let has = stats.attributes;
    let levels = i32::from(level) - 1;
    let whole = |f: Fixed| Fixed::from_int(f.to_int());

    let armor = |agi: Fixed| Fixed::from_int(base.armor) + agi.mul_ratio(1, 6);
    assert_eq!(stats.armor, armor(has.agility), "level {level} armor");
    assert_ne!(stats.armor, armor(whole(has.agility)));

    let speed =
        |agi| Fixed::from_int(base.attack_speed + base.per_level.attack_speed * levels) + agi;
    assert_eq!(stats.attack_speed, speed(has.agility), "level {level} AS");
    assert_ne!(stats.attack_speed, speed(whole(has.agility)));

    let resist =
        |int: Fixed| base.magic_resist_pct * 100 + (int * Fixed::from_ratio(25, 2)).to_int();
    assert_eq!(
        stats.magic_resist_bp,
        resist(has.intelligence),
        "level {level} MR"
    );
    assert_ne!(stats.magic_resist_bp, resist(whole(has.intelligence)));

    let hp_r = |str_| base.hp_regen + rules::HP_REGEN_PER_STRENGTH * str_;
    let mp_r = |int_| base.mana_regen + rules::MANA_REGEN_PER_INTELLIGENCE * int_;
    assert_eq!(stats.hp_regen, hp_r(has.strength), "level {level} hp_regen");
    assert_ne!(stats.hp_regen, hp_r(whole(has.strength)));
    assert_eq!(
        stats.mana_regen,
        mp_r(has.intelligence),
        "level {level} mp_regen"
    );
    assert_ne!(stats.mana_regen, mp_r(whole(has.intelligence)));

    assert_eq!(
        stats.damage,
        base.damage + base.per_level.damage * levels + has.agility.to_int(),
        "level {level} primary damage"
    );

    let mut world = World::new();
    let fiend = seated_hero(
        &mut world,
        Vec2::from_ints(5000, 5000),
        bota_proto::HeroId(1),
    );
    world.level.insert(fiend, Level(level));
    world.settle();
    let view = shown(&world, Some(Team::Radiant), fiend);
    assert_eq!(bota_core::exact_attack_speed(&view), stats.attack_speed);
    assert_eq!(view.attack_speed, stats.attack_speed.to_int());
    assert_ne!(view.attack_speed_fraction, 0, "a fraction to tell");
}

#[test]
fn shadow_fiend_stands_at_dota_numbers_from_the_first_level_to_the_last() {
    // With nothing bought: level, health, mana, attack damage (the middle of the spread),
    // milliseconds between swings, and armor in thousandths. Health and mana show their whole
    // points. Dota 7.42: base health 200 ("increased from 120"), 20 health a point of strength
    // ("decreased from 22 to 20"), paid for whole points of strength and intelligence (56.8
    // strength pays 56 points at level 15). Attack speed pays for every fraction of agility,
    // as the game's server code multiplies it unfloored (3.6 agility a level: 50.4 more at level
    // 15, a swing of 912).
    for (level, hp, mana, damage, swing, armor) in [
        (1, 580, 267, 44, 1280, 4_166),
        (15, 1320, 627, 94, 912, 12_566),
        (30, 2140, 1023, 148, 697, 21_566),
    ] {
        let mut world = World::new();
        let fiend = seated_hero(
            &mut world,
            Vec2::from_ints(5000, 5000),
            bota_proto::HeroId(1),
        );
        world.level.insert(fiend, Level(level));
        world.settle();
        let shown = world
            .view_full()
            .units
            .into_iter()
            .find(|unit| unit.hero == Some(bota_proto::HeroId(1)))
            .expect("he is projected");
        assert_eq!(shown.max_hp, hp, "level {level} health");
        assert_eq!(shown.max_mana, mana, "level {level} mana");
        assert_eq!(shown.attack_damage, damage, "level {level} damage");
        assert_eq!(shown.attack_time, swing, "level {level} swing");
        assert_eq!(
            (shown.armor * Fixed::from_int(1000)).to_int(),
            armor,
            "level {level} armor"
        );
        // A quarter, and 0.125% for each point of intelligence (7.42: "increased from 0.1% to
        // 0.125%").
        let int = (shown.attributes.intelligence * Fixed::from_ratio(25, 2)).to_int();
        assert_eq!(
            shown.magic_resist,
            Fixed::from_ratio(2_500 + int, rules::NOMINAL_BP),
            "level {level} magic resistance"
        );
        assert_eq!(shown.move_speed, Fixed::from_int(305));
        assert_eq!(shown.attack_range, Fixed::from_int(525));
    }
}

/// A creep kind, its health, its damage range and its gold range.
type Row = (&'static UnitDef, i32, (i32, i32), (i32, i32));

#[test]
fn upgraded_bounty_matches_the_previous_spawn_bounty_for_every_creep_and_step() {
    // The previous server was sampled exhaustively. Each row stores the first award and
    // the alternating increments verified across the entire sampled range.
    let mut rows = include_str!("fixtures/creep_bounties_025607d6.txt")
        .lines()
        .filter(|line| !line.starts_with('#'));
    for (name, def, last_step) in creep_bounty_cases() {
        let mut fields = rows
            .next()
            .expect("a row for each creep")
            .split_ascii_whitespace();
        assert_eq!(fields.next(), Some(name.as_str()));
        assert_eq!(
            fields
                .next()
                .expect("last step")
                .parse::<u32>()
                .expect("step count"),
            last_step,
            "{name}"
        );
        let [mut expected, odd, even]: [[i32; 3]; 3] = std::array::from_fn(|_| {
            std::array::from_fn(|_| {
                fields
                    .next()
                    .expect("bounty field")
                    .parse()
                    .expect("amount")
            })
        });
        assert!(fields.next().is_none(), "{name}: extra fields");
        for step in 0..=last_step {
            let (gold, experience) = def.upgraded_bounty(step);
            assert_eq!(
                [gold.min, gold.max, experience],
                expected,
                "{name} step {step}"
            );
            let increment = if step.is_multiple_of(2) { odd } else { even };
            for (value, change) in expected.iter_mut().zip(increment) {
                *value += change;
            }
        }
    }
    assert!(rows.next().is_none(), "unexpected creep rows");
}

#[test]
fn a_spawned_creep_pays_its_definition_bounty_with_fractional_upgrades_rounded_once() {
    static CREEP: UnitDef = UnitDef {
        bounty_gold: bota_core::GoldRange::new(30, 37),
        bounty_xp: 40,
        per_upgrade: bota_core::Growth {
            gold_halves: 3,
            xp: 7,
            ..MELEE_CREEP.per_upgrade
        },
        ..MELEE_CREEP
    };
    let mut world = World::new();
    for (upgrades, min, max, xp) in [(0, 30, 37, 40), (1, 31, 38, 47), (3, 34, 41, 61)] {
        let creep = world.spawn_creep(&CREEP, Team::Dire, Vec2::from_ints(5000, 5000), 0, upgrades);
        let spawned = world.bounty.get(creep).expect("creep bounty");
        let declared = CREEP.upgraded_bounty(upgrades);
        assert_eq!(declared, (bota_core::GoldRange::new(min, max), xp));
        assert_eq!((spawned.gold, spawned.xp), declared);
    }
}

#[test]
fn super_and_mega_creeps_match_the_table_at_fifteen_minutes() {
    // Installed 7.41f unit rows plus two upgrade cycles; Valve 7.33 changed bounty
    // growth, and 7.35 added five damage to super and mega creeps.
    let rows: [Row; 4] = [
        (&SUPER_MELEE_CREEP, 738, (45, 53), (20, 26)),
        (&MEGA_MELEE_CREEP, 1270, (101, 109), (20, 26)),
        (&SUPER_RANGED_CREEP, 511, (52, 57), (25, 31)),
        (&MEGA_RANGED_CREEP, 1015, (136, 141), (25, 31)),
    ];
    for (def, hp, damage, gold) in rows {
        let mut world = World::new();
        let creep = world.spawn_creep(def, Team::Dire, Vec2::from_ints(5000, 5000), 0, 2);
        world.settle();
        let stats = world.stats.get(creep).expect("settled");
        let bounty = world.bounty.get(creep).expect("it pays").gold;
        assert_eq!(
            (
                stats.max_hp,
                (stats.damage, stats.damage + stats.damage_spread),
                (bounty.min, bounty.max)
            ),
            (Fixed::from_int(hp), damage, gold),
            "{:?} of {hp} health",
            def.kind
        );
    }
}

/// The panel splits a hero's numbers as Dota's does: damage is white for the
/// hero's base and for every point of its primary attribute, from items too,
/// and green only for flat bonus damage; an attribute is white for what its
/// level gives and green for the rest. An Iron Branch is one more white point
/// of Shadow Fiend's damage (and of the attack speed and armor his agility
/// pays) and one green point of each attribute; Blades of Attack are green
/// damage.
#[test]
fn a_branch_is_white_damage_and_green_attributes_blades_are_green_damage() {
    use bota_client_core::{damage_range, stat_split};
    let mut world = World::new();
    let hero = hero_at(&mut world, Vec2::from_ints(5000, 5000));
    world.step();
    let panel = |world: &World| {
        let unit = shown(world, Some(Team::Radiant), hero);
        (
            damage_range(&unit),
            stat_split(&unit).expect("a hero splits"),
        )
    };
    let (bare, bare_stats) = panel(&world);
    assert_eq!(bare.bonus, 0, "nothing carried, nothing green");
    assert!(bare_stats.attributes.iter().all(|a| a.bonus == 0));
    assert_eq!(bare_stats.attack_speed.bonus, 0);
    assert_eq!(bare_stats.armor.bonus, Fixed::ZERO);
    let branch = ITEMS[usize::from(ItemId::IRON_BRANCH.0)].carried;
    assert_eq!(
        branch.attributes,
        bota_proto::Attributes::all(1),
        "a branch is a point of each"
    );
    hand_item(&mut world, hero, ItemId::IRON_BRANCH, 0);
    world.step();
    let (with_branch, stats) = panel(&world);
    assert_eq!(
        (with_branch.min, with_branch.max, with_branch.bonus),
        (bare.min + 1, bare.max + 1, 0),
        "the branch's agility is white damage"
    );
    for (now, before) in stats.attributes.iter().zip(&bare_stats.attributes) {
        assert_eq!((now.base, now.bonus), (before.base, 1), "and a green point");
    }
    assert_eq!(stats.attack_speed.base, bare_stats.attack_speed.base + 1);
    assert_eq!(stats.attack_speed.bonus, 0, "agility's pace is white");
    assert_eq!(stats.armor.bonus, Fixed::ZERO, "and so is its armor");
    let blades = ITEMS[usize::from(ItemId::BLADES_OF_ATTACK.0)]
        .carried
        .damage;
    assert!(blades > 0, "blades carry damage");
    world.inventory.get_mut(hero).expect("has a bag").slots[1] =
        Some(a_stack_of(ItemId::BLADES_OF_ATTACK, 0));
    world.step();
    let (with_blades, _) = panel(&world);
    assert_eq!(
        (with_blades.min, with_blades.bonus),
        (with_branch.min, blades),
        "flat damage is green"
    );
}

/// Dota's panel and stats tooltip as the client core splits a hero's view.
fn split_of(world: &World, hero: crate::game::Entity) -> bota_client_core::StatSplit {
    bota_client_core::stat_split(&shown(world, Some(Team::Radiant), hero)).expect("a hero")
}

/// Intelligence adds 0.125% magic resistance a point to the hero's base, as Dota 7.42's does
/// (its stats tooltip calls the sum Base Magic Resistance): the view tells it, it keeps magic
/// damage out, and the panel draws it white, a Robe's intelligence too.
#[test]
fn intelligence_adds_base_magic_resistance() {
    let mut world = World::new();
    let hero = hero_at(&mut world, Vec2::from_ints(5000, 5000));
    world.step();
    let kind = bota_core::hero_def(bota_proto::HeroId::SHADOW_FIEND)
        .expect("a hero")
        .unit;
    let expected = |world: &World| {
        let int = world
            .stats
            .get(hero)
            .expect("settled")
            .attributes
            .intelligence;
        // 0.125% a point since 7.42 ("increased from 0.1% to 0.125%").
        let bp = kind.magic_resist_pct * 100 + (int * Fixed::from_ratio(25, 2)).to_int();
        Fixed::from_ratio(bp, rules::NOMINAL_BP)
    };
    let bare = shown(&world, Some(Team::Radiant), hero);
    assert!(bare.attributes.intelligence > Fixed::ZERO);
    assert_eq!(bare.magic_resist, expected(&world), "base and intelligence");
    assert_eq!(split_of(&world, hero).magic_resist.bonus, Fixed::ZERO);
    let through = |world: &World| {
        let bp = world.stats.get(hero).expect("settled").magic_resist_bp;
        bota_core::mitigate(10_000, DamageKind::Magical, Fixed::ZERO, bp)
    };
    let before = through(&world);
    hand_item(&mut world, hero, ItemId::ROBE, 0);
    world.step();
    let robed = shown(&world, Some(Team::Radiant), hero);
    assert!(
        robed.magic_resist > bare.magic_resist,
        "a Robe's intelligence resists"
    );
    assert_eq!(robed.magic_resist, expected(&world));
    assert!(
        through(&world) < before,
        "and less magic damage gets through"
    );
    assert_eq!(
        split_of(&world, hero).magic_resist.bonus,
        Fixed::ZERO,
        "all of it white, as Dota's base"
    );
}

/// Evasion carried is in the view, all of it green on the panel: a hero has
/// none of its own. A second source stacks on the first as Dota stacks
/// evasion, each taking its share of the attacks the other lets through.
#[test]
fn evasion_carried_is_shown_green() {
    let mut world = World::new();
    let hero = hero_at(&mut world, Vec2::from_ints(5000, 5000));
    world.step();
    assert_eq!(
        shown(&world, Some(Team::Radiant), hero).evasion,
        Fixed::ZERO
    );
    hand_item(&mut world, hero, ItemId::TALISMAN_OF_EVASION, 0);
    world.step();
    let talisman = ITEMS[usize::from(ItemId::TALISMAN_OF_EVASION.0)]
        .carried
        .evasion;
    let share = talisman.fraction();
    assert!(share > Fixed::ZERO);
    assert_eq!(shown(&world, Some(Team::Radiant), hero).evasion, share);
    let split = split_of(&world, hero).evasion;
    assert_eq!(split.base, Fixed::ZERO);
    assert_eq!(split.bonus, share * Fixed::from_int(100), "percent, green");

    world.inventory.get_mut(hero).expect("a bag").slots[1] =
        Some(super::support::fresh_stack(ItemId::BUTTERFLY, 0));
    world.step();
    let butterfly = ITEMS[usize::from(ItemId::BUTTERFLY.0)].carried.evasion;
    let both = talisman.or(butterfly).fraction();
    assert!(both > butterfly.fraction() && both < share + butterfly.fraction());
    assert_eq!(shown(&world, Some(Team::Radiant), hero).evasion, both);
}

/// Status resistance applied to a hero is in the view, all of it green on
/// the panel: a hero has none of its own.
#[test]
fn applied_status_resistance_is_shown_green() {
    use crate::game::{AppliedModifier, AppliedModifiers, AppliedOrigin};
    let mut world = World::new();
    let hero = hero_at(&mut world, Vec2::from_ints(5000, 5000));
    world.step();
    assert_eq!(
        shown(&world, Some(Team::Radiant), hero).status_resist,
        Fixed::ZERO
    );
    let mut applied = AppliedModifiers::default();
    applied.push(AppliedModifier {
        spec: bota_proto::ModifierSpec {
            status_resist: 2_000,
            ..bota_proto::ModifierSpec::NOMINAL
        },
        ticks_left: None,
        origin: AppliedOrigin::Setup,
    });
    world.applied.insert(hero, applied);
    world.step();
    let fifth = Fixed::from_ratio(1, 5);
    assert_eq!(
        shown(&world, Some(Team::Radiant), hero).status_resist,
        fifth
    );
    let split = split_of(&world, hero).status_resist;
    assert_eq!(
        (split.base, split.bonus),
        (Fixed::ZERO, fifth * Fixed::from_int(100))
    );
}

#[test]
fn upgraded_creep_stats_and_bounties_match_both_sides_installed_rows() {
    for (def, scripts, hp_gain, damage_gain, gold_gain) in installed_creep_rows() {
        for (side, script) in [Team::Radiant, Team::Dire].into_iter().zip(scripts) {
            for intervals in [0, 2, rules::WAVE_UPGRADE_CAP + 1] {
                let combat = if def.tier == Some(bota_proto::CreepTier::Mega) {
                    rules::WAVE_UPGRADE_CAP
                } else {
                    intervals.min(rules::WAVE_UPGRADE_CAP)
                } as i32;
                let mut world = World::new();
                let creep = world.spawn_creep(def, side, Vec2::from_ints(5000, 5000), 0, intervals);
                world.settle();
                let stats = world.stats.get(creep).expect("settled creep");
                assert_installed_creep_stats(&world, creep, stats, script);
                assert_eq!(
                    stats.max_hp.to_int(),
                    script.first("StatusHealth").int() + combat * hp_gain,
                    "{} health",
                    script.key
                );
                assert_eq!(
                    stats.damage,
                    script.first("AttackDamageMin").int() + combat * damage_gain,
                    "{} damage",
                    script.key
                );
                assert_eq!(
                    stats.damage + stats.damage_spread,
                    script.first("AttackDamageMax").int() + combat * damage_gain,
                    "{} damage spread",
                    script.key
                );
                assert_eq!(
                    stats.armor.to_int(),
                    script.first("ArmorPhysical").int(),
                    "{} armor",
                    script.key
                );
                let bounty = world.bounty.get(creep).expect("creep bounty");
                assert_eq!(
                    bounty.gold.min,
                    script.first("BountyGoldMin").int() + intervals as i32 * gold_gain,
                    "{} minimum gold",
                    script.key
                );
                assert_eq!(
                    bounty.gold.max,
                    script.first("BountyGoldMax").int() + intervals as i32 * gold_gain,
                    "{} maximum gold",
                    script.key
                );
                assert_eq!(
                    bounty.xp,
                    script.first("BountyXP").int(),
                    "{} experience",
                    script.key
                );
            }
        }
    }
}

fn assert_installed_creep_stats(
    world: &World,
    creep: crate::game::Entity,
    stats: &Stats,
    script: bota_core::ScriptData,
) {
    assert_eq!(
        world.level.get(creep).map_or(1, |level| level.0 as i32),
        script.first("Level").int(),
        "{} NPC level",
        script.key
    );
    assert_eq!(
        stats.max_mana.to_int(),
        script.first("StatusMana").int(),
        "{} mana",
        script.key
    );
    assert_eq!(
        stats.attack_range.to_int(),
        script.first("AttackRange").int(),
        "{} attack range",
        script.key
    );
    assert_eq!(
        stats.attack_time,
        script.first("AttackRate").0 as u32,
        "{} attack time",
        script.key
    );
    assert_eq!(
        stats.hp_regen,
        Fixed::from_ratio(
            script.first("StatusHealthRegen").0,
            1000 * rules::TICKS_PER_SECOND as i32
        ),
        "{} health regeneration",
        script.key
    );
    assert_eq!(
        stats.mana_regen,
        Fixed::from_ratio(
            script.first("StatusManaRegen").0,
            1000 * rules::TICKS_PER_SECOND as i32
        ),
        "{} mana regeneration",
        script.key
    );
    assert_eq!(
        stats.magic_resist_bp,
        100 * script.first("MagicalResistance").int(),
        "{} magic resistance",
        script.key
    );
}

type InstalledCreepRow = (&'static UnitDef, [bota_core::ScriptData; 2], i32, i32, i32);

fn installed_creep_rows() -> [InstalledCreepRow; 6] {
    use bota_core::creep_data::*;
    [
        (
            &SUPER_MELEE_CREEP,
            [GOODGUYS_MELEE_UPGRADED, BADGUYS_MELEE_UPGRADED],
            19,
            2,
            0,
        ),
        (
            &MEGA_MELEE_CREEP,
            [GOODGUYS_MELEE_UPGRADED_MEGA, BADGUYS_MELEE_UPGRADED_MEGA],
            19,
            2,
            0,
        ),
        (
            &SUPER_RANGED_CREEP,
            [GOODGUYS_RANGED_UPGRADED, BADGUYS_RANGED_UPGRADED],
            18,
            3,
            3,
        ),
        (
            &MEGA_RANGED_CREEP,
            [GOODGUYS_RANGED_UPGRADED_MEGA, BADGUYS_RANGED_UPGRADED_MEGA],
            18,
            3,
            3,
        ),
        (
            &bota_core::SUPER_SIEGE_CREEP,
            [GOODGUYS_SIEGE_UPGRADED, BADGUYS_SIEGE_UPGRADED],
            0,
            0,
            0,
        ),
        (
            &bota_core::MEGA_SIEGE_CREEP,
            [GOODGUYS_SIEGE_UPGRADED_MEGA, BADGUYS_SIEGE_UPGRADED_MEGA],
            0,
            0,
            0,
        ),
    ]
}

#[test]
fn cooldown_pct_buffs_stack_multiplicatively_via_cut_rate() {
    use bota_core::{ModifierKind, NeutralAbility, Stat, cut_rate, rules};
    let mut world = World::for_match(&config(), config().rng());
    let hero = world.seats[0].unit.expect("hero");
    let octarine = bota_core::item_by_key("item_octarine_core").expect("octarine");
    let stack = crate::game::ItemStack::bought(octarine, bota_proto::SlotId(0), 0).expect("stack");
    world.inventory.get_mut(hero).expect("bag").slots[0] = Some(stack);
    let time_warp = NeutralAbility::TimeWarpAura;
    world.put_modifier(
        hero,
        crate::game::Modifier::new(
            ModifierKind::Spell {
                ability: time_warp,
                level: 1,
                amount: 0,
            },
            Some(hero),
            None,
            Some(60),
        ),
    );
    world.settle();
    let rate = world.stats.get(hero).expect("stats").cooldown_rate_bp;
    let aura_pct = match time_warp.entry().spell {
        bota_core::Spell::Aura(aura) => aura.buff.get(Stat::CooldownPct, 1),
        _ => 0,
    };
    assert!(aura_pct > 0, "Time Warp Aura grants Stat::CooldownPct");
    let octarine_cut_bp = bota_core::item_def(octarine)
        .expect("octarine def")
        .carried
        .cooldown_cut_bp;
    let expected = cut_rate(
        cut_rate(rules::NOMINAL_BP, aura_pct * rules::NOMINAL_BP / 100),
        octarine_cut_bp,
    );
    assert_eq!(
        rate, expected,
        "Stat::CooldownPct buff must stack multiplicatively via cut_rate"
    );
}

#[test]
fn modifier_admission_resists_the_base_duration_once() {
    let mut world = World::new();
    let unit = plain_creep(&mut world);
    world.settle();
    world.stats.get_mut(unit).unwrap().status_resist_bp = 2_500;
    world.put_modifier(
        unit,
        Modifier::new(ModifierKind::Stunned, None, None, Some(80)),
    );
    let stun = world.modifiers.get(unit).unwrap().active().next().unwrap();
    assert_eq!(stun.ticks_left, Some(60));
    assert_eq!(stun.ticks_total, Some(60));
}

#[test]
fn modifier_admission_respects_pierces_and_waits_out_debuff_immunity() {
    use crate::game::{ApplyCtx, BkbRule, SrRule};

    let mut world = World::new();
    let unit = plain_creep(&mut world);
    let immunity = ModifierKind::SpellImmunity;
    world.put_modifier(unit, Modifier::new(immunity, None, None, None));
    let stun = Modifier::new(ModifierKind::Stunned, None, None, Some(90));
    let ctx = |immunity| ApplyCtx {
        target: unit,
        resistance: SrRule::Ignore,
        immunity,
    };

    world.apply_modifier(ctx(BkbRule::Respect), stun);
    assert!(!world.wears_effect(unit, bota_proto::EffectId::STUNNED));
    world.apply_modifier(ctx(BkbRule::Dormant), stun);
    assert!(!world.held(unit));
    world.take_modifier(unit, immunity, None);
    assert!(world.held(unit));

    world.put_modifier(unit, Modifier::new(immunity, None, None, None));
    world.apply_modifier(ctx(BkbRule::Pierce), stun);
    assert!(world.held(unit));
}

#[test]
fn movement_flight_and_flying_vision_are_independent() {
    use bota_core::{ModFlags, StatDelta};

    for (flags, flies, flying_vision) in [
        (ModFlags::FLIES, true, false),
        (ModFlags::FLYING_VISION, false, true),
        (ModFlags::FLIES.and(ModFlags::FLYING_VISION), true, true),
    ] {
        let mut world = World::new();
        let unit = plain_creep(&mut world);
        let kind = ModifierKind::StatMod {
            effect: bota_proto::EffectId::TINY_TOSS,
            stackable: false,
            delta: StatDelta::ZERO,
            flags,
        };
        world.put_modifier(unit, Modifier::new(kind, None, None, None));
        world.settle();
        let stats = world.stats.get(unit).unwrap();
        assert_eq!((stats.flies, stats.flying_vision), (flies, flying_vision));
    }
}

#[test]
fn break_queries_share_the_modifier_and_immunity_rules() {
    assert!(ModifierKind::Broken.breaks());
    assert!(ModifierKind::SilverEdgeBreak.breaks());

    let mut world = World::new();
    let unit = plain_creep(&mut world);
    world.put_modifier(
        unit,
        Modifier::new(ModifierKind::SilverEdgeBreak, None, None, None),
    );
    assert!(world.broken(unit));
    world.put_modifier(
        unit,
        Modifier::new(ModifierKind::SpellImmunity, None, None, None),
    );
    assert!(!world.broken(unit));
}

#[test]
fn dirty_stats_match_a_full_recompute_for_dynamic_hero_stats() {
    use super::hero_harness::HeroTestFixture;
    use bota_proto::HeroId;

    for hero in [
        HeroId::HUSKAR,
        HeroId::BLOODSEEKER,
        HeroId::SLARDAR,
        HeroId::NIGHT_STALKER,
        HeroId::PUDGE,
        HeroId::SILENCER,
        HeroId::NECROPHOS,
        HeroId::LION,
        HeroId::ABYSSAL_UNDERLORD,
    ] {
        let mut fixture = HeroTestFixture::new(hero, 400);
        fixture.set_level_and_skills(fixture.hero, 18, [4, 4, 4, 3]);
        fixture.world.clock_shift.day = rules::TICKS_PER_SECOND * 300;
        fixture.world.health.get_mut(fixture.hero).unwrap().hp = Fixed::from_int(80);
        fixture.world.health.get_mut(fixture.foe).unwrap().hp = Fixed::from_int(100);
        fixture.step(2);
        fixture.world.flush_dirty_stats();
        fixture.world.assert_dirty_complete();
    }
}

#[test]
fn dirty_stats_match_a_full_recompute_for_illusions_neutrals_and_tormentor() {
    use super::hero_harness::HeroTestFixture;
    use crate::game::{IllusionLifetime, IllusionSpec, NeutralSlot};
    use bota_proto::HeroId;

    let mut fixture = HeroTestFixture::new(HeroId::SVEN, 400);
    let world = &mut fixture.world;
    let tormentor = plain_creep(world);
    world.def.insert(tormentor, Def(&bota_core::TORMENTOR));
    let bag = world.inventory.get_mut(fixture.hero).unwrap();
    let mana_draught = bota_core::item_by_key("item_mana_draught").unwrap();
    bag.neutral = Some(NeutralSlot {
        artifact: fresh_stack(mana_draught, 0),
        enchantment: fresh_stack(
            bota_core::item_by_key("item_enhancement_brawny").unwrap(),
            0,
        ),
        tier: 1,
    });
    let illusion = world
        .spawn_illusion(IllusionSpec {
            owner: fixture.hero,
            template_unit: fixture.hero,
            pos: fixture.mid,
            facing: Default::default(),
            dealt_bp: 5_000,
            taken_bp: rules::NOMINAL_BP,
            item_potency: bota_core::ItemPotency::ILLUSION,
            inflictor: None,
            lifetime: IllusionLifetime::OnIllusion(300),
            bounty_override: None,
            copy_hp_mana: true,
        })
        .unwrap();
    world.step();
    world.flush_dirty_stats();
    world.assert_dirty_complete();
    assert!(world.stats.get(illusion).is_some());
    assert!(world.stats.get(tormentor).unwrap().min_armor.is_some());
}

#[test]
fn cross_owner_spectre_illusion_ignores_template_talents_in_phase() {
    assert_cross_owner_spectre_illusion_tracks_template(World::ensure_stats);
}

#[test]
fn cross_owner_spectre_illusion_ignores_template_talents_at_flush() {
    assert_cross_owner_spectre_illusion_tracks_template(|world, _| world.flush_dirty_stats());
}

fn assert_cross_owner_spectre_illusion_tracks_template(
    settle: impl Fn(&mut World, crate::game::Entity),
) {
    use super::hero_harness::HeroTestFixture;
    use crate::game::{IllusionLifetime, IllusionSpec};
    use bota_proto::{HeroId, TalentSlot};

    let mut fixture = HeroTestFixture::new(HeroId::SPECTRE, 400);
    let spectre = fixture.hero;
    fixture.set_level_and_skills(spectre, 25, [0; 4]);
    let world = &mut fixture.world;
    let illusion = world
        .spawn_illusion(IllusionSpec {
            owner: fixture.foe,
            template_unit: spectre,
            pos: fixture.mid,
            facing: Default::default(),
            dealt_bp: 5_000,
            taken_bp: rules::NOMINAL_BP,
            item_potency: bota_core::ItemPotency::ILLUSION,
            inflictor: None,
            lifetime: IllusionLifetime::OnIllusion(300),
            bounty_override: None,
            copy_hp_mana: true,
        })
        .unwrap();
    let amps = |world: &World| {
        let stats = world.stats.get(illusion).unwrap();
        [stats.physical_amp_bp, stats.magic_amp_bp, stats.pure_amp_bp]
    };
    world.flush_dirty_stats();
    let before = amps(world);
    let talent = TalentSlot(7);
    assert_eq!(
        world.abilities.get(spectre).unwrap().talent_key(talent),
        Some("special_bonus_unique_spectre_4")
    );
    assert!(world.learn_talent(spectre, talent));
    world.ensure_stats(spectre);
    settle(world, illusion);
    assert_eq!(amps(world), before);
    world.assert_dirty_complete();

    world.flush_dirty_stats();
    assert!(world.despawn(spectre));
    settle(world, illusion);
    assert_eq!(amps(world), before);
    world.assert_dirty_complete();
}

#[test]
fn idle_lane_creep_skips_stat_flush_after_its_first_tick() {
    let mut world = World::new();
    let creep = world.spawn_unit(&MELEE_CREEP, Team::Radiant, Vec2::from_ints(9000, 9000));
    world.settle();
    assert!(world.stats_were_flushed(creep));
    world.step();
    assert!(!world.stats_were_flushed(creep));
}

#[test]
fn settled_shadow_fiend_reuses_stats_with_an_unchanged_book() {
    let mut fixture =
        super::hero_harness::HeroTestFixture::new(bota_proto::HeroId::SHADOW_FIEND, 400);
    fixture.world.flush_dirty_stats();
    assert!(!fixture.world.needs_stat_settlement(fixture.hero, &mut None));
    fixture.world.step();
    assert!(!fixture.world.stats_were_flushed(fixture.hero));
}

#[test]
fn bag_clock_invalidates_stats_when_boots_become_unmuted() {
    let mut fixture =
        super::hero_harness::HeroTestFixture::new(bota_proto::HeroId::SHADOW_FIEND, 400);
    let world = &mut fixture.world;
    let mut boots = fresh_stack(ItemId::BOOTS, 0);
    boots.mute = 2;
    world.inventory.get_mut(fixture.hero).unwrap().slots[0] = Some(boots);
    world.flush_dirty_stats();
    let muted = world.stats.get(fixture.hero).unwrap().move_speed;

    world.tick_gear();
    world.flush_dirty_stats();
    assert!(!world.stats_were_flushed(fixture.hero));

    world.tick_gear();
    world.flush_dirty_stats();
    assert!(world.stats.get(fixture.hero).unwrap().move_speed > muted);
}

#[test]
fn a_consumed_moon_shard_invalidates_the_seats_cached_stats() {
    let mut fixture =
        super::hero_harness::HeroTestFixture::new(bota_proto::HeroId::SHADOW_FIEND, 400);
    let world = &mut fixture.world;
    let before = world.stats.get(fixture.hero).unwrap().attack_speed;
    assert!(world.grant_upgrade_on(fixture.hero, bota_core::HeroUpgrade::MoonShard));
    world.ensure_stats(fixture.hero);
    assert_eq!(
        world.stats.get(fixture.hero).unwrap().attack_speed - before,
        Fixed::from_int(bota_core::MOON_SHARD_CONSUMED_AS)
    );
}

#[test]
fn oblivion_savant_reads_tower_losses_between_stat_flushes() {
    let mut fixture = super::hero_harness::HeroTestFixture::new(bota_proto::HeroId::PUGNA, 400);
    let world = &mut fixture.world;
    world.flush_dirty_stats();
    let before = world.stats.get(fixture.hero).unwrap().spell_amp_bonus_bp;
    world.pugna.destroyed_towers += 1;
    world.ensure_stats(fixture.hero);
    assert!(world.stats.get(fixture.hero).unwrap().spell_amp_bonus_bp > before);
    world.pugna.destroyed_towers += 1;
    let before = world.stats.get(fixture.hero).unwrap().spell_amp_bonus_bp;
    world.flush_dirty_stats();
    assert!(world.stats.get(fixture.hero).unwrap().spell_amp_bonus_bp > before);
}

#[test]
fn map2_stat_flush_skips_most_bodies_in_lane_play() {
    use bota_proto::{HeroId, Pick, SlotId};

    let mut config = config_with_rules(MapId(0), bota_proto::RulePreset::SoloMid);
    config.picks.push(Pick {
        slot: SlotId(1),
        team: Team::Dire,
        hero: HeroId::SHADOW_FIEND,
    });
    let mut world = World::for_match(&config, config.rng());
    world.clock_shift.game = world.schedule().first_wave() - 1;
    // Sample live waves and camps after the first minute's natural spawns.
    for _ in 0..=rules::NEUTRAL_SPAWN_PERIOD_TICKS {
        world.step();
    }
    let mut total = 0;
    let mut derived = 0;
    for _ in 0..1_800 {
        world.step();
        let (flushed, population) = world.stats_flush_counts();
        derived += flushed;
        total += population;
    }
    eprintln!(
        "Map2 stat flushes: {derived}/{total} ({:.3})",
        derived as f64 / total as f64
    );
    assert!(
        2 * derived < total,
        "Map2 should reuse the cache for most bodies"
    );
}

#[test]
fn corrosive_weaponry_rank_changes_update_a_creep_that_keeps_its_stacks() {
    use super::hero_harness::HeroTestFixture;
    use bota_core::{Dispel, StatDelta};
    use bota_proto::{AbilityId, EffectId, HeroId};

    let mut fixture = HeroTestFixture::new(HeroId::ALCHEMIST, 400);
    let world = &mut fixture.world;
    let creep = plain_creep(world);
    let stacks = ModifierKind::Stacks {
        effect: EffectId::CORROSIVE_WEAPONRY,
        max_stacks: 5,
        stacks: 5,
        per_stack: StatDelta::ZERO,
        dispel: Dispel::Basic,
    };
    world.put_modifier(
        creep,
        Modifier::new(
            stacks,
            Some(fixture.hero),
            Some(Inflictor::Ability(AbilityId::CORROSIVE_WEAPONRY)),
            Some(120),
        ),
    );
    world.flush_dirty_stats();
    assert!(world.stats_were_flushed(creep));
    let speed = world.stats.get(creep).unwrap().move_speed;
    let book = world.abilities.get_mut(fixture.hero).unwrap();
    book.slots
        .iter_mut()
        .find(|slot| slot.id == AbilityId::CORROSIVE_WEAPONRY)
        .unwrap()
        .level = 4;
    world.flush_dirty_stats();
    assert!(world.stats_were_flushed(creep));
    assert!(world.stats.get(creep).unwrap().move_speed < speed);
    let speed = world.stats.get(creep).unwrap().move_speed;
    learn_stat_test_talent(
        world,
        fixture.hero,
        "special_bonus_unique_alchemist_weaponry_power",
    );
    world.ensure_stats(fixture.hero);
    world.ensure_stats(creep);
    assert!(world.stats.get(creep).unwrap().move_speed < speed);
    assert!(world.wears(creep, stacks));
}

#[test]
fn beastmaster_talent_updates_a_neutral_dominated_by_the_helm() {
    use super::hero_harness::{HeroTestFixture, give_item};
    use crate::game::wire_id;
    use bota_core::NeutralKind;
    use bota_proto::{HeroId, SlotId, Target};

    let mut fixture = HeroTestFixture::new(HeroId::BEASTMASTER, 400);
    let world = &mut fixture.world;
    let helm = ItemId::HELM_OF_THE_DOMINATOR;
    give_item(world, fixture.hero, SlotId(0), helm);
    let creep = world.spawn_neutral(
        NeutralKind::Kobold,
        fixture.mid + Vec2::from_ints(200, 0),
        0,
        0,
    );
    world.settle();
    assert!(world.use_item(
        fixture.hero,
        0,
        Target::Unit(wire_id(creep)),
        &mut Vec::new()
    ));
    world.flush_dirty_stats();
    let before = world.stats.get(creep).unwrap().max_hp;
    learn_stat_test_talent(world, fixture.hero, "special_bonus_unique_beastmaster_6");
    world.flush_dirty_stats();
    assert_eq!(
        world.stats.get(creep).unwrap().max_hp,
        before + Fixed::from_int(300)
    );
}

fn learn_stat_test_talent(world: &mut World, hero: crate::game::Entity, key: &str) {
    use bota_proto::TalentSlot;

    let book = world.abilities.get_mut(hero).unwrap();
    let talent = (0..TalentSlot::COUNT)
        .map(TalentSlot)
        .find(|&slot| book.talent_key(slot) == Some(key))
        .expect("talent in current ability book");
    book.talents = book.talents.with(talent);
}

fn timer_stat_mod(effect: bota_proto::EffectId) -> ModifierKind {
    ModifierKind::StatMod {
        effect,
        stackable: false,
        delta: bota_core::StatDelta {
            move_speed_pct: if effect == bota_proto::EffectId::FIREFLY {
                50
            } else {
                0
            },
            attack_speed: if effect == bota_proto::EffectId::FIREFLY {
                0
            } else {
                100
            },
            ..bota_core::StatDelta::ZERO
        },
        flags: bota_core::ModFlags::NONE,
    }
}

#[test]
fn countdowns_invalidate_each_decaying_stat_modifier() {
    use ModifierKind::*;
    use bota_proto::EffectId;

    let cases = [
        (PurgeSlow { rate: 6 }, 6, 3),
        (
            SuppressBuff {
                speed_pct: 50,
                rate: 6,
            },
            6,
            3,
        ),
        (
            ModifierKind::RuneInvisibility,
            bota_core::INVISIBILITY_FADE_TICKS + 6,
            1,
        ),
        (
            ShadowStrike {
                slow_pct: 60,
                tick_damage: 0,
                interval_ticks: 30,
                since: 0,
                scepter_scream: false,
                damage_amp_bp: 0,
            },
            6,
            3,
        ),
        (
            BloodslingerDebuff {
                slow_min_pct: 0,
                slow_max_pct: 60,
                total_ticks: 6,
                dps: 0,
                since: 0,
                damage_amp_bp: 0,
            },
            6,
            3,
        ),
        (
            ViperStrike {
                dps: 0,
                move_slow_pct: 60,
                attack_slow: 60,
                since: 0,
                damage_amp_bp: 0,
            },
            6,
            3,
        ),
        (timer_stat_mod(EffectId::TIME_DILATION_SELFBUFF), 6, 3),
        (timer_stat_mod(EffectId::FIREFLY), 6, 3),
    ];
    for (kind, duration, changes) in cases {
        assert_countdown_changes_stats(kind, duration, changes);
    }
}

fn assert_countdown_changes_stats(kind: ModifierKind, duration: u32, changes: u8) {
    let mut world = World::new();
    let creep = plain_creep(&mut world);
    let mut modifier = Modifier::new(kind, None, None, Some(duration));
    assert!(modifier.clock_affects_stats(), "{kind:?}");
    if kind == ModifierKind::RuneInvisibility {
        // Begin one tick before the fade threshold.
        modifier.ticks_left = Some(7);
    } else if matches!(kind, ModifierKind::PurgeSlow { .. }) {
        // Skip the opening buckets where the movement floor masks changes.
        modifier.ticks_left = Some(4);
    }
    world.modifiers.get_mut(creep).unwrap().0.push(modifier);
    world.flush_dirty_stats();
    for _ in 0..changes {
        let before = *world.stats.get(creep).unwrap();
        world.tick_gear();
        world.flush_dirty_stats();
        assert!(world.stats_were_flushed(creep), "{kind:?}");
        assert_ne!(*world.stats.get(creep).unwrap(), before, "{kind:?}");
    }
}

#[test]
fn ensuring_an_aura_receiver_notices_break_after_the_source_was_settled() {
    use bota_core::{Buff, Stat};
    use bota_proto::EffectId;

    let mut world = World::new();
    let source = plain_creep(&mut world);
    let receiver = plain_creep(&mut world);
    let aura = crate::game::StatBuff {
        effect: EffectId::BATTLE_HUNGER_SELF_MOVESPEED,
        buff: Buff::flat(&[(Stat::MaxHpPct, 50)]),
        undispellable: false,
    };
    world.put_modifier(
        receiver,
        aura.modifier(Some(source), None, None).with_breakable(true),
    );
    world.flush_dirty_stats();
    world.ensure_stats(receiver);
    let with_aura = world.stats.get(receiver).unwrap().max_hp;
    world.put_modifier(
        source,
        Modifier::new(ModifierKind::Broken, None, None, None),
    );
    world.ensure_stats(source);
    world.ensure_stats(receiver);
    assert!(world.stats.get(receiver).unwrap().max_hp < with_aura);
}

#[test]
fn chilling_touch_cooldown_dirties_the_range_only_when_it_becomes_ready() {
    use crate::game::{AbilityBook, AbilityState};
    use bota_proto::AbilityId;

    let mut world = World::new();
    let creep = plain_creep(&mut world);
    world.wtf = true;
    world.mana.insert(creep, Mana::new(Fixed::ZERO));
    world.abilities.insert(
        creep,
        AbilityBook {
            slots: vec![AbilityState {
                id: AbilityId::CHILLING_TOUCH,
                level: 1,
                cooldown: 2,
                auto_cast: true,
            }],
            ..AbilityBook::default()
        },
    );
    world.flush_dirty_stats();
    assert_eq!(
        world.stats.get(creep).unwrap().chilling_touch_range,
        Fixed::ZERO
    );

    world.tick_gear();
    world.flush_dirty_stats();
    assert!(!world.stats_were_flushed(creep));

    world.tick_gear();
    world.flush_dirty_stats();
    assert!(world.stats_were_flushed(creep));
    assert!(world.stats.get(creep).unwrap().chilling_touch_range > Fixed::ZERO);
}

#[test]
fn cached_structure_guard_expires_when_its_protector_falls() {
    let mut world = World::on_map(map_of(MapId(0)));
    let tower = |world: &World, tier| {
        let (_, _, at) = world
            .map
            .radiant_towers
            .iter()
            .copied()
            .find(|&(lane, level, _)| lane == rules::LANE_MID && level == tier)
            .expect("mid tower");
        structure_at(world, at)
    };
    let protector = tower(&world, 1);
    let guarded = tower(&world, 2);

    world.refresh_stats(); // Consume the initial Backdoor Protection writes.
    world.refresh_stats();
    assert!(world.stats.get(guarded).unwrap().invulnerable);
    assert!(!world.stats_were_flushed(guarded));

    world.health.get_mut(protector).unwrap().hp = Fixed::ZERO;
    world.refresh_stats();
    assert!(!world.stats.get(guarded).unwrap().invulnerable);
    assert!(!world.stats_were_flushed(guarded));
}
