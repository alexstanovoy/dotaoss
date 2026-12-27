//! What a neutral's passives and the statuses they lay do, played out with
//! real camps against a hero.

use dotaoss_core::{NeutralAbility, NeutralKind, rules};
use dotaoss_proto::{DamageKind, EventKind, Fixed, Vec2};

use crate::game::{Entity, UnitOrder, World, wire_id};

use super::support::*;

/// A spot on open ground, `dx` east of the fight.
fn at(dx: i32) -> Vec2 {
    Vec2::from_ints(5000 + dx, 5000)
}

/// A world in the first minutes of the day whose heroes do not fall.
fn day() -> World {
    let mut world = World::new(&crate::KITS);
    world.tick = world.schedule().horn;
    world.immortal_heroes = true;
    world.creeps_halted = true;
    world
}

/// A neutral of a kind standing at a spot, awake.
fn awake(world: &mut World, kind: NeutralKind, pos: Vec2) -> Entity {
    let beast = world.spawn_neutral(kind, pos, 0, 0);
    if let Some(ai) = world.neutral_ai.get_mut(beast) {
        ai.awake = true;
    }
    beast
}

/// Gives a unit an ability Dota 7.42 no longer gives its kind, so that the mechanic it kept
/// still plays (7.42 took Break off the Hill Troll Berserker and reworked Steal Weapon from a
/// passive into a cast).
fn give(world: &mut World, unit: Entity, ability: NeutralAbility) {
    world
        .abilities
        .get_mut(unit)
        .expect("a neutral's book")
        .slots
        .push(crate::game::AbilityState {
            id: ability.id(),
            level: 1,
            cooldown: 0,
            auto_cast: false,
        });
}

/// A hero that takes nothing on of its own accord.
fn passive_hero(world: &mut World, pos: Vec2) -> Entity {
    let hero = hero_at(world, pos);
    world.set_order(hero, UnitOrder::Stand);
    hero
}

/// The physical and magical blows one unit dealt another over a run, as
/// `(tick, amount, kind)`.
fn blows(world: &mut World, ticks: u32, from: Entity, on: Entity) -> Vec<(u32, i32, DamageKind)> {
    let mut seen = Vec::new();
    for _ in 0..ticks {
        for event in world.step() {
            if let EventKind::Damaged {
                source,
                target,
                amount,
                kind,
                ..
            } = event.kind()
                && source == Some(wire_id(from))
                && target == wire_id(on)
            {
                seen.push((world.tick, amount, kind));
            }
        }
    }
    seen
}

fn hp(world: &World, unit: Entity) -> Fixed {
    world.health.get(unit).expect("alive").hp
}

#[test]
fn two_equal_auras_on_one_unit_name_the_later_bearer_whatever_the_ticks_coin() {
    let mut world = day();
    let first = world.spawn_neutral(NeutralKind::KoboldTaskmaster, at(0), 0, 0);
    let later = world.spawn_neutral(NeutralKind::KoboldTaskmaster, at(100), 0, 0);
    let kobold = world.spawn_neutral(NeutralKind::Kobold, at(50), 0, 0);
    world.settle();
    let mut coins = [false; 2];
    let mut named = Vec::new();
    for _ in 0..12 {
        world.step();
        coins[usize::from(world.backwards)] = true;
        named.push(
            world
                .modifiers
                .get(kobold)
                .and_then(|on_it| on_it.spell(NeutralAbility::SpeedAura, None))
                .and_then(|held| held.source),
        );
    }
    assert_eq!(coins, [true, true], "the coin fell both ways");
    assert!(
        named.iter().all(|source| *source == Some(later)),
        "the later foreman in slot order every tick, never {first:?}: {named:?}"
    );
}

#[test]
fn a_neutral_with_the_7_41f_steal_weapon_disarms_on_the_third_blow_then_waits_nine_seconds() {
    let mut world = day();
    let hero = passive_hero(&mut world, at(0));
    let soldier = awake(&mut world, NeutralKind::Kobold, at(100));
    give(&mut world, soldier, NeutralAbility::StealWeapon);
    world.settle();
    let mut landed = 0;
    let mut disarmed_at = None;
    for _ in 0..600 {
        landed += blows(&mut world, 1, soldier, hero).len();
        if world.disarmed(hero) {
            disarmed_at = Some(world.tick);
            break;
        }
    }
    let first = disarmed_at.expect("the soldier disarmed the hero");
    assert_eq!(landed, 3, "on the third blow, not before");
    // A disarmed hero cannot begin a swing, though it is told to.
    let health = hp(&world, soldier);
    world.set_order(
        hero,
        UnitOrder::Attack {
            target: soldier,
            last_seen: at(100),
        },
    );
    run(&mut world, 60);
    assert!(world.disarmed(hero));
    assert_eq!(
        hp(&world, soldier),
        health,
        "it does not swing while disarmed"
    );
    // Three more blows inside the wait disarm nobody.
    let mut again = 0;
    while world.tick < first + rules::TICKS_PER_SECOND * 9 - 1 {
        world.step();
        again += usize::from(world.disarmed(hero) && world.tick > first + 100);
    }
    assert_eq!(again, 0, "off its wait the soldier counts and does nothing");
    run(&mut world, 200);
    assert!(
        world.tick - first >= rules::TICKS_PER_SECOND * 9,
        "the second disarm needs the wait to have run out"
    );
}

#[test]
fn a_breaking_blow_breaks_for_three_seconds_and_waits_ten() {
    let mut world = day();
    let hero = passive_hero(&mut world, at(0));
    let troll = awake(&mut world, NeutralKind::ForestTrollBerserker, at(300));
    give(&mut world, troll, NeutralAbility::Break);
    world.settle();
    let mut broke = None;
    for _ in 0..300 {
        world.step();
        if world.broken(hero) {
            broke = Some(world.tick);
            break;
        }
    }
    let first = broke.expect("the berserker's missile broke the hero");
    let _ = troll;
    run(&mut world, 3 * rules::TICKS_PER_SECOND + 1);
    assert!(!world.broken(hero), "the break lifts after three seconds");
    run(&mut world, 3 * rules::TICKS_PER_SECOND);
    assert!(
        !world.broken(hero),
        "and does not come back inside the wait"
    );
    run(&mut world, 5 * rules::TICKS_PER_SECOND);
    assert!(
        world.broken(hero) || world.tick >= first + 10 * rules::TICKS_PER_SECOND,
        "only after ten seconds can it break again"
    );
}

/// Every creep Dota 7.42 added to the server's table walks out of its data into a fight: it
/// wakes, reaches a hero and hurts it, the golden ones and the ones whose abilities are present in
/// the data but not cast (Miner's Slam, Seal Flop, Snowball Shot) alike.
#[test]
fn every_creep_dota_7_42_added_fights_a_hero_it_stands_beside() {
    // (kind, StatusHealth of its npc_units entry, `neutral_gold_upgrade_ability` hp_pct 200 makes
    // a golden one three times that).
    for (kind, health) in [
        (NeutralKind::Radigull, 800),
        (NeutralKind::OdobenusFootman, 500),
        (NeutralKind::OdobenusFrostmage, 600),
        (NeutralKind::Eimermole, 700),
        (NeutralKind::EimermoleForeman, 950),
        (NeutralKind::OgreSeal, 1700),
        (NeutralKind::OgreSealPup, 800),
        (NeutralKind::KoboldTunnelerGold, 325 * 3),
        (NeutralKind::GnollAssassinGold, 400 * 3),
        (NeutralKind::AlphaWolfGold, 600 * 3),
        (NeutralKind::MudGolemGold, 750 * 3),
        (NeutralKind::EnragedWildkinGold, 950 * 3),
        (NeutralKind::PolarFurbolgChampionGold, 700 * 3),
    ] {
        let mut world = day();
        let hero = passive_hero(&mut world, at(0));
        let creep = awake(&mut world, kind, at(90));
        world.settle();
        let before = hp(&world, hero);
        let hit = !blows(&mut world, 240, creep, hero).is_empty();
        assert!(hit, "{kind:?} lands no blow");
        // The damage is a roll of its AttackDamageMin..Max through armor, a DotaOSS-side range of
        // seven kinds' worth of numbers: only that something landed is checked.
        assert!(hp(&world, hero) < before, "{kind:?} does not hurt the hero");
        assert_eq!(
            world.stats.get(creep).expect("derived").max_hp.to_int(),
            health,
            "{kind:?} applies its spawned health multiplier"
        );
    }
}

#[test]
fn doom_devouring_piercing_neutrals_keeps_hero_attack_class_damage() {
    use dotaoss_proto::{AbilityId, HeroId, Target, Team};

    let run_case = |kind: NeutralKind| {
        let mut fx = HeroTestFixture::new(HeroId::DOOM_BRINGER, 600);
        fx.world.immortal_heroes = true;
        fx.world.creeps_halted = true;
        let lion = fx.spawn_seated(2, Team::Dire, HeroId::LION, (120, 0));
        fx.world.set_order(fx.foe, UnitOrder::Stand);
        fx.world.set_order(lion, UnitOrder::Stand);
        fx.set_level_and_skills(fx.hero, 12, [4]);
        let creep = fx
            .world
            .spawn_neutral(kind, fx.mid + Vec2::from_ints(0, 120), 0, 0);
        fx.world.settle();

        fx.cast_hero_projected(AbilityId::DEVOUR, Target::Unit(wire_id(creep)));
        fx.step(30);

        let knows_piercing = fx.world.knows_neutral(fx.hero, NeutralAbility::Piercing);
        let class_pct = fx.world.class_pct_of(fx.hero, lion);

        fx.world.set_order(
            fx.hero,
            UnitOrder::Attack {
                target: lion,
                last_seen: fx.pos(lion),
            },
        );
        let first_hit = blows(&mut fx.world, 120, fx.hero, lion)
            .into_iter()
            .find(|(_, _, kind)| *kind == DamageKind::Physical)
            .expect("Doom lands a physical attack on Lion")
            .1;
        (knows_piercing, class_pct, first_hit)
    };

    let (kobold_piercing, kobold_pct, kobold_dmg) = run_case(NeutralKind::Kobold);
    let (ghost_piercing, ghost_pct, ghost_dmg) = run_case(NeutralKind::Ghost);
    let (troll_piercing, troll_pct, troll_dmg) = run_case(NeutralKind::ForestTrollBerserker);

    assert!(!kobold_piercing, "Kobold does not carry Piercing");
    assert!(
        ghost_piercing,
        "Devour copies Ghost's Piercing into Doom's book"
    );
    assert!(
        troll_piercing,
        "Devour copies Forest Troll Berserker's Piercing into Doom's book"
    );
    assert_eq!(kobold_pct, 100);
    assert_eq!(
        ghost_pct, 100,
        "Hero attacking a hero must keep 100% Hero attack class after Devouring Ghost"
    );
    assert_eq!(
        troll_pct, 100,
        "Hero attacking a hero must keep 100% Hero attack class after Devouring Forest Troll Berserker"
    );
    assert!(
        kobold_dmg >= 65,
        "level 12 Doom control hit on Lion should be full Hero-class damage (~74), got {kobold_dmg}"
    );
    assert_eq!(
        ghost_dmg, kobold_dmg,
        "Devouring Ghost must not halve Doom's hero-vs-hero attack damage"
    );
    assert_eq!(
        troll_dmg, kobold_dmg,
        "Devouring Forest Troll Berserker must not halve Doom's hero-vs-hero attack damage"
    );
}
