//! Neutral camps casting: a real camp, fought by heroes, lets its spells go
//! when Dota's neutral AI does, and each spell does what it should.

use bota_core::{
    ModifierKind, NeutralAbility, NeutralKind, Spell, point_ahead, rules, ticks_of_ms,
};
use bota_proto::{
    DamageKind, EffectId, EventKind, Fixed, HeroId, Inflictor, SlotId, StatusFlags, Target, Team,
    Vec2,
};

use crate::game::{Entity, MatchRng, Purpose, UnitOrder, World, wire_id};

use super::support::*;

const CAMP: Vec2 = Vec2::from_ints(5000, 5000);

/// A world in daylight where heroes never die.
fn day() -> World {
    let mut world = World::new();
    world.tick = world.schedule().horn;
    world.immortal_heroes = true;
    world.creeps_halted = true;
    world
}

/// A Radiant hero that stays where it stands and strikes at nothing.
fn bystander(world: &mut World, at: Vec2) -> Entity {
    let hero = hero_at(world, at);
    world.set_order(hero, UnitOrder::Stand);
    hero
}

/// Wakes a camp onto a hero, with the blow of a hero that stands by.
fn rouse(world: &mut World, beast: Entity, by: Entity) {
    world.push_hit(Some(by), beast, 1, DamageKind::Physical, None);
    world.step();
}

/// Sets a unit's health to a share of its maximum.
fn set_health_pct(world: &mut World, unit: Entity, pct: i32) {
    let most = world.stats.get(unit).expect("derived").max_hp.to_int();
    world.health.get_mut(unit).expect("alive").hp = Fixed::from_int(most * pct / 100);
}

/// Steps until the unit casts the ability, at most `ticks` ticks. The world
/// is left in the tick of the cast.
fn until_cast(world: &mut World, caster: Entity, ability: NeutralAbility, ticks: u32) -> bool {
    for _ in 0..ticks {
        let events = world.step();
        let cast = events.iter().any(|event| {
            matches!(event.kind(), EventKind::AbilityCast { caster: who, ability: id, .. }
                if who == wire_id(caster) && id == ability.id())
        });
        if cast {
            return true;
        }
    }
    false
}

/// How many times anything casts the ability over `ticks` ticks.
fn casts_over(world: &mut World, ability: NeutralAbility, ticks: u32) -> usize {
    let mut cast = 0;
    for _ in 0..ticks {
        cast += world
            .step()
            .iter()
            .filter(|event| {
                matches!(event.kind(), EventKind::AbilityCast { ability: id, .. } if id == ability.id())
            })
            .count();
    }
    cast
}

/// The modifier a spell left on a unit, if it wears one.
fn spell_on(world: &World, unit: Entity, wanted: NeutralAbility) -> Option<(u8, u16)> {
    world
        .modifiers
        .get(unit)?
        .active()
        .find_map(|held| match held.kind {
            ModifierKind::Spell {
                ability,
                level,
                amount,
            } if ability == wanted => Some((level, amount)),
            _ => None,
        })
}

fn cooldown_of(world: &World, unit: Entity, wanted: NeutralAbility) -> u32 {
    world
        .abilities
        .get(unit)
        .expect("a book")
        .slots
        .iter()
        .find(|slot| slot.id == wanted.id())
        .expect("it carries the spell")
        .cooldown
}

#[test]
fn satyr_mana_burn_breaks_an_equal_distance_tie_with_the_match_seed() {
    let mut winners = [false; 2];
    for stream in 0..16 {
        let mut world = day();
        world.rng = MatchRng::new(&[0; 32], stream);
        let satyr = world.spawn_neutral(NeutralKind::SatyrSoulstealer, CAMP, 1, 0);
        let candidates = [
            bystander(&mut world, CAMP + Vec2::from_ints(250, 0)),
            bystander(&mut world, CAMP + Vec2::from_ints(-250, 0)),
        ];
        let ai = world.neutral_ai.get_mut(satyr).expect("camp AI");
        ai.awake = true;
        ai.roused_by = Some(candidates[0]);
        world.settle();
        // Both heroes are within the KV range at equal distance. The match's
        // seeded tie order makes the same choice regardless of entity order.
        let expected =
            usize::from(world.tie_key(satyr, candidates[1]) < world.tie_key(satyr, candidates[0]));
        winners[expected] = true;
        world.tick_neutral_spells();
        assert_eq!(
            world.pending_cast(satyr).map(|cast| cast.target()),
            Some(Target::Unit(wire_id(candidates[expected])))
        );
        assert!(until_cast(&mut world, satyr, NeutralAbility::ManaBurn, 30));
    }
    assert_eq!(winners, [true, true]);
}

fn health_of(world: &World, unit: Entity) -> i32 {
    world.health.get(unit).expect("alive").hp.to_int()
}

#[test]
fn the_conqueror_stomps_when_three_enemies_stand_within_250_and_not_for_two() {
    for (standing, stomps) in [(2, true), (1, false)] {
        let mut world = day();
        let khan = world.spawn_neutral(NeutralKind::CentaurKhan, CAMP, 1, 0);
        let heroes: Vec<Entity> = (0..standing)
            .map(|at| bystander(&mut world, CAMP + Vec2::from_ints(120, 60 * at - 60)))
            .collect();
        world.settle();
        rouse(&mut world, khan, heroes[0]);
        let went = until_cast(&mut world, khan, NeutralAbility::WarStomp, 120);
        assert_eq!(went, stomps, "{standing} enemies close to the Conqueror");
        if stomps {
            for hero in heroes {
                assert!(carries(&world, hero, ModifierKind::Stunned), "stunned");
            }
        }
    }
}

#[test]
fn a_sleeping_camp_casts_nothing_and_a_roused_one_only_as_often_as_its_cooldown_lets_it() {
    let mut world = day();
    world.tick = world.schedule().horn + rules::HALF_DAY_TICKS + 30 * rules::TICKS_PER_SECOND;
    let khan = world.spawn_neutral(NeutralKind::CentaurKhan, CAMP, 1, 0);
    let heroes: Vec<Entity> = (0..3)
        .map(|at| bystander(&mut world, CAMP + Vec2::from_ints(120, 60 * at - 60)))
        .collect();
    world.settle();
    let asleep = casts_over(
        &mut world,
        NeutralAbility::WarStomp,
        20 * rules::TICKS_PER_SECOND,
    );
    assert_eq!(asleep, 0, "three heroes at its feet, but it sleeps");
    rouse(&mut world, khan, heroes[0]);
    let roused = casts_over(
        &mut world,
        NeutralAbility::WarStomp,
        30 * rules::TICKS_PER_SECOND,
    );
    assert_eq!(roused, 3, "a stomp every 12 s, at 0, 12 and 24 s of 30");
}

#[test]
fn the_hellbear_smasher_slows_what_its_clap_catches() {
    let mut world = day();
    let bear = world.spawn_neutral(NeutralKind::PolarFurbolgUrsaWarrior, CAMP, 1, 0);
    let heroes = [
        bystander(&mut world, CAMP + Vec2::from_ints(120, 40)),
        bystander(&mut world, CAMP + Vec2::from_ints(120, -40)),
    ];
    world.settle();
    let before = world.stats.get(heroes[0]).expect("derived").move_speed;
    rouse(&mut world, bear, heroes[0]);
    assert!(until_cast(
        &mut world,
        bear,
        NeutralAbility::ThunderClap,
        120
    ));
    world.settle();
    let after = world.stats.get(heroes[0]).expect("derived").move_speed;
    // movespeed_slow -25 of the hero's 305.
    assert_eq!(before, Fixed::from_int(305));
    assert_eq!(
        after,
        Fixed::from_ratio(305 * 3, 4),
        "the clap slows by a quarter"
    );
    assert!(spell_on(&world, heroes[1], NeutralAbility::ThunderClap).is_some());
    for hero in heroes {
        assert_ne!(
            shown(&world, Some(Team::Radiant), hero).statuses.bits & StatusFlags::SLOWED,
            0,
            "a view tells the clap's slow"
        );
    }
}

#[test]
fn a_shard_golem_hurls_its_boulder_at_a_unit_under_300_health_and_the_other_waits() {
    // Dota 7.42 gave the Mud Golem the Hurl Big Boulder; the Shard Golem keeps Hurl Boulder.
    let mut world = day();
    let golems = [
        world.spawn_neutral(NeutralKind::MudGolemSplit, CAMP, 1, 0),
        world.spawn_neutral(
            NeutralKind::MudGolemSplit,
            CAMP + Vec2::from_ints(0, 90),
            1,
            0,
        ),
    ];
    let hero = bystander(&mut world, CAMP + Vec2::from_ints(300, 0));
    world.settle();
    set_health_pct(&mut world, hero, 30);
    // 30% of the hero's 580 health (200 base + 19 strength * 20).
    assert_eq!(health_of(&world, hero), 174);
    rouse(&mut world, golems[0], hero);
    let mut casts = 0;
    let mut stunned = false;
    let mut blows = Vec::new();
    for _ in 0..ticks_of_ms(4500) {
        for event in world.step() {
            match event.kind() {
                EventKind::AbilityCast { ability, .. }
                    if ability == NeutralAbility::HurlBoulder.id() =>
                {
                    casts += 1;
                }
                EventKind::Damaged {
                    target,
                    amount,
                    inflictor: Some(Inflictor::Ability(id)),
                    ..
                } if target == wire_id(hero) && id == NeutralAbility::HurlBoulder.id() => {
                    blows.push(amount);
                }
                _ => {}
            }
        }
        stunned |= carries(&world, hero, ModifierKind::Stunned);
    }
    assert_eq!(casts, 1, "one boulder, and the other golem waits");
    assert!(stunned, "the boulder stuns on arriving");
    // 75 magical through Shadow Fiend's 27 % resistance: 54.75, reported 55.
    assert_eq!(blows, [55], "and hurts");
}

#[test]
fn a_boulder_names_its_spell_and_its_golem_in_flight_in_its_blow_and_on_its_stun() {
    // Dota's tracking missile, its blow in the combat log and the stun's
    // buff icon all name the Hurl Boulder, and the stun names the golem.
    let mut world = day();
    let golem = world.spawn_neutral(NeutralKind::MudGolemSplit, CAMP, 1, 0);
    let hero = bystander(&mut world, CAMP + Vec2::from_ints(300, 0));
    world.settle();
    set_health_pct(&mut world, hero, 30);
    rouse(&mut world, golem, hero);
    let boulder = Some(Inflictor::Ability(NeutralAbility::HurlBoulder.id()));
    let (mut flew, mut struck) = (false, None);
    for _ in 0..ticks_of_ms(4500) {
        let events = world.step();
        let view = world.view(Team::Radiant);
        flew |= view.projectiles.iter().any(|shot| {
            shot.inflictor == boulder
                && shot.source == Some(wire_id(golem))
                && shot.target == Some(wire_id(hero))
        });
        let blow = events.iter().find_map(|event| match event.kind() {
            EventKind::Damaged {
                source,
                target,
                inflictor,
                ..
            } if source == Some(wire_id(golem)) && target == wire_id(hero) => Some(inflictor),
            _ => None,
        });
        if let Some(inflictor) = blow.filter(|inflictor| inflictor.is_some()) {
            let stun = shown(&world, Some(Team::Radiant), hero)
                .effects
                .into_iter()
                .find(|effect| effect.id == EffectId::STUNNED)
                .expect("the boulder stuns as it hits");
            struck = Some((inflictor, stun));
            break;
        }
    }
    assert!(
        flew,
        "the boulder in flight names its spell, its golem and the hero"
    );
    let (inflictor, stun) = struck.expect("the boulder lands");
    assert_eq!(inflictor, boulder, "its blow names the spell");
    assert_eq!(stun.inflictor, boulder, "so does the stun");
    assert_eq!(
        stun.caster,
        Some(wire_id(golem)),
        "and the stun names the golem"
    );
    assert_eq!(
        stun.ticks_total,
        Some(ticks_of_ms(500)),
        "the boulder's duration 0.5"
    );
    assert_eq!(
        stun.ticks_left, stun.ticks_total,
        "a stun just put on is whole"
    );
}

#[test]
fn a_golem_leaves_a_healthy_unit_alone() {
    let mut world = day();
    let golem = world.spawn_neutral(NeutralKind::MudGolem, CAMP, 1, 0);
    let hero = bystander(&mut world, CAMP + Vec2::from_ints(300, 0));
    world.settle();
    rouse(&mut world, golem, hero);
    assert_eq!(casts_over(&mut world, NeutralAbility::HurlBoulder, 120), 0);
}

#[test]
fn the_summoner_raises_skeletons_below_half_its_health() {
    for (pct, raises) in [(40, true), (70, false)] {
        let mut world = day();
        let troll = world.spawn_neutral(NeutralKind::DarkTrollWarlord, CAMP, 1, 0);
        let hero = bystander(&mut world, CAMP + Vec2::from_ints(200, 0));
        world.settle();
        set_health_pct(&mut world, troll, pct);
        rouse(&mut world, troll, hero);
        let went = until_cast(&mut world, troll, NeutralAbility::RaiseDead, 120);
        assert_eq!(went, raises, "at {pct}% health");
        let skeletons: Vec<Entity> = world
            .entities
            .iter()
            .filter(|unit| world.neutral.get(*unit) == Some(&NeutralKind::SkeletonWarrior))
            .collect();
        assert_eq!(skeletons.len(), if raises { 3 } else { 0 });
        world.step();
        for skeleton in skeletons {
            let stats = world.stats.get(skeleton).expect("derived");
            // The level's own, and the three skeletons' Rally, two each.
            assert_eq!(
                (stats.max_hp.to_int(), stats.damage),
                (250, 12 + 3 * 2),
                "the level's own, rallied"
            );
            let left = life_left(&world, skeleton).expect("they live a while");
            // duration 35, the cast's own tick and the one step since it.
            assert_eq!(left, ticks_of_ms(35_000) - 1);
            assert_eq!(
                world.camp_home.get(skeleton).map(|home| home.camp),
                Some(Some(1))
            );
        }
    }
}

#[test]
fn the_frogs_spikes_stun_and_the_others_hold_off_for_five_seconds() {
    let mut world = day();
    let frogs = [
        world.spawn_neutral(NeutralKind::Froglet, CAMP, 1, 0),
        world.spawn_neutral(NeutralKind::Froglet, CAMP + Vec2::from_ints(0, 70), 1, 0),
    ];
    let hero = bystander(&mut world, CAMP + Vec2::from_ints(200, 30));
    let _crowd_b = bystander(&mut world, CAMP + Vec2::from_ints(220, -40));
    let _crowd_c = bystander(&mut world, CAMP + Vec2::from_ints(240, 80));
    world.settle();
    rouse(&mut world, frogs[0], hero);
    assert!(
        until_cast(&mut world, frogs[0], NeutralAbility::ArmOfTheDeep, 120)
            || until_cast(&mut world, frogs[1], NeutralAbility::ArmOfTheDeep, 1)
    );
    let mut waiting = frogs.map(|frog| cooldown_of(&world, frog, NeutralAbility::ArmOfTheDeep));
    waiting.sort();
    assert_eq!(
        waiting,
        [ticks_of_ms(5000), ticks_of_ms(16_000)],
        "the one that must wait five seconds and the one that cast, its own 16"
    );
    run(&mut world, 10);
    assert!(
        carries(&world, hero, ModifierKind::Stunned),
        "the tentacles stun"
    );
    assert_eq!(
        casts_over(&mut world, NeutralAbility::ArmOfTheDeep, ticks_of_ms(4000)),
        0
    );
}

#[test]
fn the_marshmage_puts_a_bubble_on_an_ally_below_half_health() {
    let mut world = day();
    let mage = world.spawn_neutral(NeutralKind::GrownFrogMage, CAMP, 1, 0);
    let kobold = world.spawn_neutral(NeutralKind::Kobold, CAMP + Vec2::from_ints(60, 60), 1, 0);
    let hero = bystander(&mut world, CAMP + Vec2::from_ints(300, 0));
    world.settle();
    rouse(&mut world, mage, hero);
    assert_eq!(
        casts_over(&mut world, NeutralAbility::WaterBubbleMedium, 90),
        0,
        "all well"
    );
    set_health_pct(&mut world, kobold, 40);
    assert!(until_cast(
        &mut world,
        mage,
        NeutralAbility::WaterBubbleMedium,
        60
    ));
    let (level, soak) = spell_on(&world, kobold, NeutralAbility::WaterBubbleMedium)
        .expect("the hurt ally wears it");
    assert_eq!((level, soak), (1, 150));
    assert!(spell_on(&world, mage, NeutralAbility::WaterBubbleMedium).is_none());
}

#[test]
fn the_thunderhide_frenzies_itself_when_fighting_and_slams_a_crowd() {
    let mut world = day();
    let lizard = world.spawn_neutral(NeutralKind::BigThunderLizard, CAMP, 1, 0);
    let heroes: Vec<Entity> = (0..3)
        .map(|at| hero_at(&mut world, CAMP + Vec2::from_ints(110, 50 * at - 50)))
        .collect();
    for hero in &heroes {
        world.set_order(
            *hero,
            UnitOrder::Attack {
                target: lizard,
                last_seen: CAMP,
            },
        );
    }
    world.settle();
    let plain = world.stats.get(lizard).expect("derived").attack_speed;
    rouse(&mut world, lizard, heroes[0]);
    assert!(until_cast(&mut world, lizard, NeutralAbility::Frenzy, 90));
    assert!(spell_on(&world, lizard, NeutralAbility::Frenzy).is_some());
    world.settle();
    // attackspeed_bonus 75.
    assert_eq!(
        world.stats.get(lizard).expect("derived").attack_speed,
        plain + Fixed::from_int(75)
    );
    assert!(
        until_cast(&mut world, lizard, NeutralAbility::Slam, 240),
        "three beset it"
    );
    assert!(
        heroes
            .iter()
            .all(|hero| spell_on(&world, *hero, NeutralAbility::Slam).is_some())
    );
}

#[test]
fn a_ripper_pushes_a_hero_chasing_another_away() {
    let mut world = day();
    let ripper = world.spawn_neutral(NeutralKind::EnragedWildkin, CAMP, 1, 0);
    let chaser = hero_at(&mut world, CAMP + Vec2::from_ints(200, 0));
    let chased = world.spawn_hero(
        Team::Dire,
        CAMP + Vec2::from_ints(500, 0),
        SlotId(1),
        HeroId::SHADOW_FIEND,
    );
    world.set_order(chased, UnitOrder::Stand);
    world.set_order(
        chaser,
        UnitOrder::Attack {
            target: chased,
            last_seen: CAMP,
        },
    );
    world.settle();
    let start = world.pos(chaser).expect("placed");
    rouse(&mut world, ripper, chaser);
    assert!(until_cast(
        &mut world,
        ripper,
        NeutralAbility::Hurricane,
        120
    ));
    let from = world.pos(ripper).expect("placed");
    run(&mut world, 30);
    let end = world.pos(chaser).expect("placed");
    let gap = |one: Vec2, other: Vec2| bota_core::isqrt64(one.distance_squared(other)) / 65_536;
    assert_eq!(
        (gap(start, from), gap(end, from)),
        (200, 600),
        "carried 400 (distance) away from the Ripper"
    );
}

#[test]
fn the_banisher_purges_a_hero_wearing_a_buff_and_the_slow_falls() {
    let mut world = day();
    let satyr = world.spawn_neutral(NeutralKind::SatyrTrickster, CAMP, 1, 0);
    let hero = bystander(&mut world, CAMP + Vec2::from_ints(120, 0));
    world.settle();
    put_on(&mut world, hero, ModifierKind::Hastened { pct: 20 }, 600);
    rouse(&mut world, satyr, hero);
    assert!(until_cast(&mut world, satyr, NeutralAbility::Purge, 120));
    assert!(
        !carries(&world, hero, ModifierKind::Hastened { pct: 0 }),
        "the buff is gone"
    );
    let (_, slow) = spell_on(&world, hero, NeutralAbility::Purge).expect("slowed");
    assert_eq!(slow, 80, "Dota 7.42: the Banisher's base slow is 80%");
    world.settle();
    // base_slow 80 of 305 is 61, under Dota's movement speed floor.
    assert_eq!(
        world.stats.get(hero).expect("derived").move_speed,
        Fixed::from_int(100),
        "an 80% slow"
    );
    run(&mut world, rules::TICKS_PER_SECOND * 2 + 3);
    let (_, later) = spell_on(&world, hero, NeutralAbility::Purge).expect("still slowed");
    assert_eq!(
        later, 48,
        "a fifth of the 80% off each second (purge_rate 5)"
    );
}

#[test]
fn the_banisher_purges_a_feasting_fiend_and_his_feast_ends() {
    // Dota's Feast of Souls is basic-dispellable (SPELL_DISPELLABLE_YES): a
    // feasting hero is one a purge goes for, and the purge ends the feast.
    let mut world = day();
    let satyr = world.spawn_neutral(NeutralKind::SatyrTrickster, CAMP, 1, 0);
    let fiend = bystander(&mut world, CAMP + Vec2::from_ints(120, 0));
    world.settle();
    let plain = world.stats.get(fiend).expect("derived").attack_speed;
    assert!(world.cast_feast(fiend, 0));
    rouse(&mut world, satyr, fiend);
    assert!(
        until_cast(&mut world, satyr, NeutralAbility::Purge, 120),
        "the satyr purges the feasting fiend"
    );
    world.step();
    let shown = shown(&world, None, fiend);
    assert!(
        shown
            .effects
            .iter()
            .all(|effect| effect.id != EffectId::FEASTING),
        "the feast is off him"
    );
    assert_eq!(shown.attack_speed, plain.to_int(), "and so is its haste");
}

#[test]
fn the_stormcrafter_chains_lightning_off_a_weakened_attacker() {
    let mut world = day();
    let harpy = world.spawn_neutral(NeutralKind::HarpyStorm, CAMP, 1, 0);
    let first = hero_at(&mut world, CAMP + Vec2::from_ints(250, 0));
    let second = bystander(&mut world, CAMP + Vec2::from_ints(700, 0));
    world.set_order(
        first,
        UnitOrder::Attack {
            target: harpy,
            last_seen: CAMP,
        },
    );
    world.settle();
    set_health_pct(&mut world, first, 20);
    let (hp, other) = (health_of(&world, first), health_of(&world, second));
    // 20% of the hero's 580 health.
    assert_eq!(hp, 116);
    rouse(&mut world, harpy, first);
    assert!(until_cast(
        &mut world,
        harpy,
        NeutralAbility::ChainLightning,
        120
    ));
    assert_eq!(
        health_of(&world, second),
        other,
        "it has not reached it yet"
    );
    let damage: Vec<_> = (0..12)
        .flat_map(|_| world.step())
        .filter_map(|event| match event.kind() {
            EventKind::Damaged {
                target,
                amount,
                inflictor: Some(Inflictor::Ability(id)),
                ..
            } if target == wire_id(second) && id == NeutralAbility::ChainLightning.id() => {
                Some(amount)
            }
            _ => None,
        })
        .collect();
    // The rank-one chain deals 90 Magical through Shadow Fiend’s 27% resistance.
    assert_eq!(damage, [66]);
}

/// A neutral's Chain Lightning leaps on after its caster falls (its chain outlives its source, as
/// it always did; an item's stops with its wielder): the stormcrafter is killed (a lethal blow
/// laid on the queue) after its cast, another of the camp keeping the leap in sight, and the
/// bystander is still struck.
#[test]
fn the_stormcrafters_lightning_leaps_on_after_it_falls() {
    let mut world = day();
    let harpy = world.spawn_neutral(NeutralKind::HarpyStorm, CAMP, 1, 0);
    let first = hero_at(&mut world, CAMP + Vec2::from_ints(250, 0));
    let second = bystander(&mut world, CAMP + Vec2::from_ints(700, 0));
    world.set_order(
        first,
        UnitOrder::Attack {
            target: harpy,
            last_seen: CAMP,
        },
    );
    world.settle();
    set_health_pct(&mut world, first, 20);
    rouse(&mut world, harpy, first);
    assert!(until_cast(
        &mut world,
        harpy,
        NeutralAbility::ChainLightning,
        120
    ));
    let watcher = world.spawn_neutral(
        NeutralKind::HarpyStorm,
        CAMP + Vec2::from_ints(500, 300),
        1,
        0,
    );
    world.set_order(watcher, UnitOrder::Stand);
    world.push_hit(None, harpy, 1_000_000, DamageKind::Pure, None);
    world.step();
    assert!(!world.alive(harpy));
    let damage: Vec<_> = (0..12)
        .flat_map(|_| world.step())
        .filter_map(|event| match event.kind() {
            EventKind::Damaged {
                target,
                amount,
                inflictor: Some(Inflictor::Ability(id)),
                ..
            } if target == wire_id(second) && id == NeutralAbility::ChainLightning.id() => {
                Some(amount)
            }
            _ => None,
        })
        .collect();
    // The rank-one chain deals 90 Magical through Shadow Fiend’s 27% resistance.
    assert_eq!(damage, [66]);
}

#[test]
fn the_troll_ensnares_a_hero_when_heroes_of_both_sides_are_near() {
    let mut world = day();
    let troll = world.spawn_neutral(NeutralKind::DarkTroll, CAMP, 1, 0);
    let target = bystander(&mut world, CAMP + Vec2::from_ints(250, 0));
    let rival = world.spawn_hero(
        Team::Dire,
        CAMP + Vec2::from_ints(-300, 0),
        SlotId(1),
        HeroId::SHADOW_FIEND,
    );
    world.set_order(rival, UnitOrder::Stand);
    world.settle();
    rouse(&mut world, troll, target);
    assert!(until_cast(&mut world, troll, NeutralAbility::Ensnare, 120));
    run(&mut world, 20);
    assert!(
        carries(&world, target, ModifierKind::Rooted),
        "the net holds"
    );
}

#[test]
fn the_bruiser_smashes_ahead_of_itself_when_hurt() {
    let mut world = day();
    let ogre = world.spawn_neutral(NeutralKind::OgreMauler, CAMP, 1, 0);
    let hero = bystander(&mut world, CAMP + Vec2::from_ints(150, 0));
    world.settle();
    set_health_pct(&mut world, ogre, 60);
    rouse(&mut world, ogre, hero);
    // Dota 7.42: it tries at a 25% chance and waits eight seconds after a miss, so one attempt
    // falls every eight seconds. The match is seeded, so this is deterministic; the bound is the
    // rule's: sixteen attempts all missing would be a 1% chance.
    let attempts = 16;
    let smash = NeutralAbility::OgreSmash.id();
    let damage = (0..attempts * ticks_of_ms(8000)).find_map(|_| {
        // Ogre Smash uses the victim’s current HP. Level-one Shadow Fiend
        // has 200 base plus 20 × 19 STR, for 580 full HP.
        world.health.get_mut(hero).unwrap().hp = Fixed::from_int(580);
        super::hero_harness::damage_from(&world.step(), ogre, hero, Some(Inflictor::Ability(smash)))
    });
    assert!(carries(&world, hero, ModifierKind::Stunned));
    // (200 + 8% of 580) Magical through 27% MR leaves 179.872.
    assert_eq!(damage, Some(180));
}

#[test]
fn a_player_controlled_ogre_releases_smash_after_its_shorter_cast_point() {
    use bota_proto::{AbilitySlot, Order, Target};

    let (mut world, _) = match_hero();
    let ogre = world.spawn_neutral(NeutralKind::OgreMauler, CAMP, 1, 0);
    world.set_team(ogre, Team::Radiant);
    world.owner.insert(ogre, SlotId(0));
    world.neutral_ai.remove(ogre);
    let ability = NeutralAbility::OgreSmash;
    let slot = world
        .abilities
        .get(ogre)
        .unwrap()
        .slots
        .iter()
        .position(|state| state.id == ability.id())
        .unwrap();
    world.settle();
    let target = Target::Pos(CAMP);
    advance_validated(
        &mut world,
        Some(ogre),
        Order::Cast {
            slot: AbilitySlot(slot as u8),
            target,
        },
    );
    assert!(
        matches!(
            world.action.get(ogre).map(|action| action.state),
            Some(crate::game::ActionState::CastAbility {
                phase: crate::game::ActionPhase::Before { progress: 0 },
                ..
            })
        ),
        "the player starts the Ogre's cast"
    );

    let cast_point = ticks_of_ms(1400);
    let view = world.view(Team::Radiant);
    let cast = view
        .unit(crate::game::wire_id(ogre))
        .expect("visible Ogre")
        .cast
        .expect("projected Smash windup");
    assert_eq!(cast.ability, Some(ability.id()));
    assert_eq!(cast.goes_off_in, cast_point);

    assert!(!until_cast(&mut world, ogre, ability, cast_point - 1));
    assert!(
        until_cast(&mut world, ogre, ability, 1),
        "the cast releases at 1.4 seconds"
    );
}

#[test]
fn a_ripper_dying_in_a_camp_sometimes_has_the_wildwing_raise_a_tornado() {
    let mut raised = 0;
    for stream in 0..60 {
        let mut world = day();
        world.rng = MatchRng::new(&[0; 32], stream);
        let wing = world.spawn_neutral(NeutralKind::Wildkin, CAMP, 1, 0);
        let ripper = world.spawn_neutral(
            NeutralKind::EnragedWildkin,
            CAMP + Vec2::from_ints(0, 90),
            1,
            0,
        );
        let hero = bystander(&mut world, CAMP + Vec2::from_ints(300, 0));
        world.settle();
        rouse(&mut world, wing, hero);
        world.push_hit(Some(hero), ripper, 100_000, DamageKind::Pure, None);
        world.step();
        let find_tornado = |world: &World| {
            world
                .entities
                .iter()
                .find(|unit| world.neutral.get(*unit) == Some(&NeutralKind::WildkinTornado))
        };
        let mut tornado = find_tornado(&world);
        for _ in 0..30 {
            if tornado.is_some() {
                break;
            }
            world.step();
            tornado = find_tornado(&world);
        }
        if let Some(tornado) = tornado {
            raised += 1;
            let left = life_left(&world, tornado).expect("it stands a while");
            // At commitment it has the KV 10-second channel plus its 10-second linger.
            assert_eq!(left, 20 * rules::TICKS_PER_SECOND);
            assert!(
                world
                    .pos(tornado)
                    .expect("placed")
                    .within(world.pos(hero).expect("placed"), Fixed::from_int(600))
            );
        }
    }
    assert!(
        (8..=32).contains(&raised),
        "a third of the time: {raised} of 60"
    );
}

#[test]
fn the_spells_that_are_never_cast_stay_uncast() {
    let uncast: Vec<_> = bota_core::NEUTRALS
        .iter()
        .flat_map(|def| def.abilities.iter())
        .filter(|a| matches!(a.spell(), Spell::Uncast))
        .collect();
    assert!(
        uncast.is_empty(),
        "all neutral abilities are now implemented rather than Spell::Uncast: {uncast:?}"
    );
}

#[test]
fn enemy_purge_ignores_slam_as_a_reason_to_cast_and_preserves_it_when_removing_haste() {
    let mut world = day();
    let satyr = world.spawn_neutral(NeutralKind::SatyrTrickster, CAMP, 1, 0);
    let hero = bystander(&mut world, CAMP + Vec2::from_ints(120, 0));
    world.settle();
    put_on(
        &mut world,
        hero,
        ModifierKind::Spell {
            ability: NeutralAbility::RoshanSlam,
            level: 1,
            amount: 0,
        },
        600,
    );
    rouse(&mut world, satyr, hero);
    assert!(
        !until_cast(&mut world, satyr, NeutralAbility::Purge, 60),
        "an enemy slow is not a buff to purge"
    );
    put_on(&mut world, hero, ModifierKind::Hastened { pct: 20 }, 600);
    assert!(until_cast(&mut world, satyr, NeutralAbility::Purge, 120));
    assert!(!carries(&world, hero, ModifierKind::Hastened { pct: 0 }));
    assert!(
        spell_on(&world, hero, NeutralAbility::RoshanSlam).is_some(),
        "enemy Purge leaves harmful effects alone"
    );
}

/// Dota 7.42, Kobold Soldier: "Steal Weapon: Ability Reworked. After a 1s cast time, pierces all
/// enemies in a line, dealing 50/60/70/80 magical damage and applying Break for 3/3.5/4/4.5s to
/// all affected units. Cast Range 500. No Mana Cost. Cooldown: 9s". The game reads the Break from
/// the ability's own `break_duration` at its level (5 s at level four; the patch note says 4.5 s, the script 5 s).
#[test]
fn a_kobold_soldier_casts_steal_weapon_down_a_line_breaking_and_hurting_everyone_on_it() {
    let mut world = day();
    let soldier = world.spawn_neutral(NeutralKind::KoboldTunneler, CAMP, 1, 0);
    let front = bystander(&mut world, CAMP + Vec2::from_ints(200, 0));
    let behind = bystander(&mut world, CAMP + Vec2::from_ints(400, 0));
    let aside = bystander(&mut world, CAMP + Vec2::from_ints(300, 400));
    world.settle();
    let aside_hp = health_of(&world, aside);
    rouse(&mut world, soldier, front);
    assert!(
        until_cast(
            &mut world,
            soldier,
            NeutralAbility::StealWeaponCast,
            60 * rules::TICKS_PER_SECOND
        ),
        "it casts at the hero it fights"
    );
    let break_left = |world: &World, unit| {
        world.modifiers.get(unit).and_then(|on_it| {
            on_it
                .active()
                .find(|held| held.kind == ModifierKind::Broken)
                .and_then(|held| held.ticks_left)
        })
    };
    let mut first_left = None;
    let mut events = Vec::new();
    for _ in 0..7 {
        events.extend(world.step());
        first_left = first_left.or_else(|| break_left(&world, front));
    }
    assert_eq!(
        first_left,
        Some(ticks_of_ms(3000)),
        "level one breaks for the script's 3 s, whole as it lands"
    );
    assert!(
        carries(&world, front, ModifierKind::Broken),
        "the nearest is broken"
    );
    assert!(
        carries(&world, behind, ModifierKind::Broken),
        "so is the one behind it: it pierces"
    );
    assert!(
        !carries(&world, aside, ModifierKind::Broken),
        "one off the line is not"
    );
    // Steal Weapon deals 50 Magical through Shadow Fiend’s 27% resistance.
    for target in [front, behind] {
        assert_eq!(
            super::hero_harness::damage_from(
                &events,
                soldier,
                target,
                Some(Inflictor::Ability(NeutralAbility::StealWeaponCast.id())),
            ),
            Some(37)
        );
    }
    assert_eq!(
        health_of(&world, aside),
        aside_hp,
        "and only the line takes damage"
    );
}

/// Dota 7.42, Mud Golem: "Hurl Boulder ability replaced with Hurl Big Boulder. After a 1s windup,
/// throws a big slow boulder that deals 75/85/95/105 physical damage and stuns all enemies for 2s
/// in a 175 area. Cast Range: 800. No Mana Cost. Cooldown: 15s. Cast Point: 1s".
#[test]
fn a_mud_golem_hurls_a_big_boulder_that_stuns_everyone_within_175_of_where_it_lands() {
    let mut world = day();
    let golem = world.spawn_neutral(NeutralKind::MudGolem, CAMP, 1, 0);
    let hit = bystander(&mut world, CAMP + Vec2::from_ints(300, 0));
    let near = bystander(&mut world, CAMP + Vec2::from_ints(300, 150));
    let far = bystander(&mut world, CAMP + Vec2::from_ints(300, 500));
    world.settle();
    rouse(&mut world, golem, hit);
    assert!(
        until_cast(
            &mut world,
            golem,
            NeutralAbility::HurlBigBoulder,
            60 * rules::TICKS_PER_SECOND
        ),
        "it throws at the hero it fights"
    );
    run(&mut world, ticks_of_ms(800) - 1);
    assert!(
        !carries(&world, hit, ModifierKind::Stunned),
        "the boulder is still flying"
    );
    assert!(
        world.view_full().projectiles.iter().any(|shot| {
            shot.inflictor == Some(Inflictor::Ability(NeutralAbility::HurlBigBoulder.id()))
        }),
        "the in-flight boulder is projected"
    );
    let mut blow = 0;
    for _ in 0..=ticks_of_ms(400) {
        for event in world.step() {
            if let EventKind::Damaged {
                target,
                amount,
                inflictor: Some(Inflictor::Ability(id)),
                ..
            } = event.kind()
                && target == wire_id(hit)
                && id == NeutralAbility::HurlBigBoulder.id()
            {
                blow += amount;
            }
        }
        if carries(&world, hit, ModifierKind::Stunned) {
            break;
        }
    }
    assert!(
        carries(&world, hit, ModifierKind::Stunned),
        "the hero it aimed at is stunned"
    );
    assert!(
        carries(&world, near, ModifierKind::Stunned),
        "and the one within 175 of it"
    );
    assert!(
        !carries(&world, far, ModifierKind::Stunned),
        "not the one 500 away"
    );
    // base_damage 75 physical through the hero's armor of 4.1667 (25 agility / 6): 60 in Dota.
    assert_eq!(blow, 60);
    let (_, remaining) = world
        .modifiers
        .get(hit)
        .and_then(|on_it| {
            on_it
                .active()
                .find(|held| held.kind == ModifierKind::Stunned)
        })
        .map(|held| (held.kind, held.ticks_left))
        .expect("the stun");
    assert_eq!(remaining, Some(ticks_of_ms(2000)), "for two seconds");
}

/// Put the next roll in the requested range before letting the real AI take it.
fn stage_neutral_cast_roll(world: &mut World, range: std::ops::Range<u32>) {
    let stream = world.rng.global(Purpose::NeutralCast);
    for _ in 0..512 {
        if range.contains(&stream.clone().below(100)) {
            return;
        }
        stream.below(100);
    }
    panic!("required neutral cast roll was absent");
}

#[test]
fn a_neutral_that_lets_its_chance_pass_tries_again_exactly_eight_seconds_later() {
    let mut world = day();
    let ogre = world.spawn_neutral(NeutralKind::OgreMauler, CAMP, 1, 0);
    let hero = bystander(&mut world, CAMP + Vec2::from_ints(150, 0));
    world.settle();
    set_health_pct(&mut world, ogre, 60);
    stage_neutral_cast_roll(&mut world, 25..100);
    rouse(&mut world, ogre, hero);

    let deadline = (0..30)
        .find_map(|_| {
            world.step();
            world.neutral_cast_wait.get(ogre).copied()
        })
        .expect("the staged miss starts a wait");
    assert_eq!(deadline, world.tick + ticks_of_ms(8000));
    stage_neutral_cast_roll(&mut world, 0..25);
    while world.tick + 1 < deadline {
        world.step();
        assert_eq!(world.neutral_cast_wait.get(ogre), Some(&deadline));
        assert!(world.pending_cast(ogre).is_none());
    }
    world.step();
    assert_eq!(world.tick, deadline);
    assert!(!world.neutral_cast_wait.contains(ogre));
    assert!(
        world.pending_cast(ogre).is_some()
            || matches!(
                world.action.get(ogre).map(|action| action.state),
                Some(crate::game::ActionState::CastAbility { .. })
            )
    );
}

/// The damage `source`'s spell `ability` deals `target` on each tick of the next `ticks` ticks:
/// `(ticks since the call, amount)` for every blow.
fn blows_over(
    world: &mut World,
    source: Entity,
    target: Entity,
    ability: NeutralAbility,
    ticks: u32,
) -> Vec<(u32, i32)> {
    let mut blows = Vec::new();
    for tick in 0..ticks {
        for event in world.step() {
            if let EventKind::Damaged {
                source: Some(by),
                target: on,
                amount,
                inflictor: Some(Inflictor::Ability(id)),
                ..
            } = event.kind()
                && by == wire_id(source)
                && on == wire_id(target)
                && id == ability.id()
            {
                blows.push((tick, amount));
            }
        }
    }
    blows
}

#[test]
fn the_foremans_slam_strikes_three_pulses_300_ahead_each_for_the_whole_damage() {
    let mut world = day();
    let foreman = world.spawn_neutral(NeutralKind::EimermoleForeman, CAMP, 1, 0);
    let facing = world.transform.get(foreman).expect("placed").facing;
    let spot = point_ahead(CAMP, facing, rules::units(300));
    let inside = bystander(&mut world, spot + Vec2::from_ints(0, 150));
    let edge = bystander(&mut world, point_ahead(spot, facing, rules::units(290)));
    let outside = bystander(&mut world, point_ahead(spot, facing, rules::units(340)));
    // The mirror of the spot across the Foreman: 300 behind it.
    let behind = bystander(
        &mut world,
        Vec2 {
            x: CAMP.x + CAMP.x - spot.x,
            y: CAMP.y + CAMP.y - spot.y,
        },
    );
    world.settle();
    assert!(world.cast_spell(foreman, NeutralAbility::MinersSlam, 1, Target::Pos(spot)));
    let pulses = blows_over(&mut world, foreman, inside, NeutralAbility::MinersSlam, 60);
    assert_eq!(pulses.len(), 3, "three pulses: {pulses:?}");
    let ticks: Vec<u32> = pulses.iter().map(|(tick, _)| *tick).collect();
    // The cast goes off just before the first step, whose tick takes the first pulse's blow;
    // the others strike 0.3 s and 0.6 s after the cast, on the ticks they are due.
    let beat = ticks_of_ms(300);
    assert_eq!(ticks, [0, beat - 1, 2 * beat - 1], "0.3 s apart");
    // 50 magical through Shadow Fiend's 27 % resistance: 36.5, reported 37.
    assert_eq!(
        pulses.iter().map(|&(_, amount)| amount).collect::<Vec<_>>(),
        [37; 3]
    );
    let edged = blows_over(&mut world, foreman, edge, NeutralAbility::MinersSlam, 1);
    assert!(edged.is_empty(), "the pulses are over: {edged:?}");
    assert_eq!(health_gap(&world, outside), 0, "340 from the spot is out");
    assert_eq!(
        health_gap(&world, behind),
        0,
        "the spot is ahead, not round the caster"
    );
}

#[test]
fn the_slam_slows_to_a_standstill_for_two_tenths_of_a_second_after_each_pulse() {
    let mut world = day();
    let foreman = world.spawn_neutral(NeutralKind::EimermoleForeman, CAMP, 1, 0);
    let facing = world.transform.get(foreman).expect("placed").facing;
    let spot = point_ahead(CAMP, facing, rules::units(300));
    let hero = bystander(&mut world, spot);
    world.settle();
    let before = world.stats.get(hero).expect("derived").move_speed;
    assert!(world.cast_spell(foreman, NeutralAbility::MinersSlam, 1, Target::Pos(spot)));
    world.step();
    assert!(spell_on(&world, hero, NeutralAbility::MinersSlam).is_some());
    assert_eq!(before, Fixed::from_int(305));
    let slowed = world.stats.get(hero).expect("derived").move_speed;
    assert_eq!(
        slowed,
        Fixed::from_int(100),
        "slow_pct 100: down to Dota's speed floor"
    );
    let last_pulse = 2 * ticks_of_ms(300);
    for _ in 0..last_pulse + ticks_of_ms(200) + 2 {
        world.step();
    }
    assert!(spell_on(&world, hero, NeutralAbility::MinersSlam).is_none());
}

/// The health a unit has lost of its maximum.
fn health_gap(world: &World, unit: Entity) -> i32 {
    world.stats.get(unit).expect("derived").max_hp.to_int() - health_of(world, unit)
}

#[test]
fn the_seals_flop_leaps_400_twice_landing_each_time_for_250_and_a_standstill_for_1_5_seconds() {
    let mut world = day();
    let seal = world.spawn_neutral(NeutralKind::OgreSeal, CAMP, 1, 0);
    let facing = world.transform.get(seal).expect("placed").facing;
    let aside = Vec2::from_ints(0, 150);
    let first = bystander(
        &mut world,
        point_ahead(CAMP + aside, facing, rules::units(400)),
    );
    let second = bystander(
        &mut world,
        point_ahead(CAMP + aside, facing, rules::units(800)),
    );
    world.settle();
    assert!(world.cast_spell(seal, NeutralAbility::SealFlop, 1, Target::None));
    // 400 at 800 a second speeding up by 1250 a second takes 0.384 s.
    let leap = ticks_of_ms(384);
    let mut landed = Vec::new();
    for tick in 1..=3 * leap {
        for event in world.step() {
            if let EventKind::Damaged {
                source: Some(by),
                target,
                amount,
                inflictor: Some(Inflictor::Ability(id)),
                ..
            } = event.kind()
                && by == wire_id(seal)
                && id == NeutralAbility::SealFlop.id()
            {
                landed.push((tick, target, amount));
            }
        }
    }
    assert_eq!(
        landed.len(),
        2,
        "one landing for each, two leaps in all: {landed:?}"
    );
    assert_eq!(landed[0].1, wire_id(first));
    assert_eq!(landed[1].1, wire_id(second));
    assert_eq!(
        (landed[0].0, landed[1].0),
        (12, 24),
        "a leap of 0.3845 s lands on the 12th tick, the second on the 24th"
    );
    // 250 magical through Shadow Fiend's 27 % resistance: 182.5, reported 183.
    assert_eq!(
        landed
            .iter()
            .map(|&(_, _, amount)| amount)
            .collect::<Vec<_>>(),
        [183, 183]
    );
    let at = world.pos(seal).expect("placed");
    let end = point_ahead(CAMP, facing, rules::units(800));
    assert_eq!(at, end, "the seal stands 800 on");
    assert!(!world.push.contains(seal));
}

#[test]
fn the_flops_landing_slows_what_it_catches_for_1_5_seconds_and_no_more() {
    let mut world = day();
    let seal = world.spawn_neutral(NeutralKind::OgreSeal, CAMP, 1, 0);
    let facing = world.transform.get(seal).expect("placed").facing;
    let hero = bystander(
        &mut world,
        point_ahead(CAMP + Vec2::from_ints(0, 150), facing, rules::units(400)),
    );
    world.settle();
    let before = world.stats.get(hero).expect("derived").move_speed;
    assert!(world.cast_spell(seal, NeutralAbility::SealFlop, 1, Target::None));
    for _ in 0..ticks_of_ms(384) + 2 {
        world.step();
    }
    assert_eq!(before, Fixed::from_int(305));
    let slowed = world.stats.get(hero).expect("derived").move_speed;
    assert_eq!(
        slowed,
        Fixed::from_int(100),
        "slow -100: down to Dota's speed floor"
    );
    for _ in 0..ticks_of_ms(1500) + 2 {
        world.step();
    }
    assert!(spell_on(&world, hero, NeutralAbility::SealFlop).is_none());
}

/// The hits of the Snowball Shot over the next `ticks` ticks, `(tick, who)` in order: a foe's
/// damage names it; an ally's heal shows as health gained.
fn shot_hits(
    world: &mut World,
    caster: Entity,
    ally: Option<Entity>,
    kept_whole: &[Entity],
    ticks: u32,
) -> Vec<(u32, bota_proto::EntityId)> {
    let mut hits = Vec::new();
    let mut ally_health = ally.map(|ally| health_of(world, ally));
    for tick in 0..ticks {
        // A hero that cannot die still stops losing health at one point, and then no blow is
        // told.
        for unit in kept_whole {
            let most = world.stats.get(*unit).expect("derived").max_hp;
            world.health.get_mut(*unit).expect("alive").hp = most;
        }
        for event in world.step() {
            if let EventKind::Damaged {
                source: Some(by),
                target,
                inflictor: Some(Inflictor::Ability(id)),
                ..
            } = event.kind()
                && by == wire_id(caster)
                && id == NeutralAbility::SnowballShot.id()
            {
                hits.push((tick, target));
            }
        }
        if let (Some(ally), Some(before)) = (ally, ally_health) {
            let now = health_of(world, ally);
            if now > before {
                hits.push((tick, wire_id(ally)));
            }
            ally_health = Some(now);
        }
    }
    hits
}

#[test]
fn a_snowball_shot_bounces_four_times_300_milliseconds_apart_never_straight_back_onto_the_unit_it_hit()
 {
    let mut world = day();
    let mage = world.spawn_neutral(NeutralKind::WarpineRaider, CAMP, 1, 0);
    let facing = world.transform.get(mage).expect("placed").facing;
    let near = bystander(&mut world, point_ahead(CAMP, facing, rules::units(570)));
    // 300 on past the first, which puts the mage 870 from it: out of the bounce range of both.
    let far = bystander(&mut world, point_ahead(CAMP, facing, rules::units(870)));
    world.settle();
    let (near_id, far_id) = (wire_id(near), wire_id(far));
    assert!(world.cast_spell(mage, NeutralAbility::SnowballShot, 1, Target::Unit(near_id)));
    let hits = shot_hits(&mut world, mage, None, &[near, far], 60);
    let who: Vec<_> = hits.iter().map(|(_, who)| *who).collect();
    assert_eq!(
        who,
        [near_id, far_id, near_id, far_id, near_id],
        "the first hit and four bounces: {hits:?}"
    );
    assert!(hits[0].0 > 1, "the first hit follows the shot's flight");
    let beat = ticks_of_ms(300);
    let gaps: Vec<u32> = hits.windows(2).map(|pair| pair[1].0 - pair[0].0).collect();
    assert_eq!(gaps, [beat; 4], "0.3 s between the hits");
}

#[test]
fn a_snowball_shot_heals_an_ally_it_bounces_to_by_its_damage_and_slows_a_foe_for_one_second() {
    let mut world = day();
    let mage = world.spawn_neutral(NeutralKind::WarpineRaider, CAMP, 1, 0);
    let facing = world.transform.get(mage).expect("placed").facing;
    let foe = bystander(&mut world, point_ahead(CAMP, facing, rules::units(570)));
    let ally = world.spawn_neutral(
        NeutralKind::OgreMauler,
        point_ahead(CAMP, facing, rules::units(870)),
        1,
        0,
    );
    world.settle();
    set_health_pct(&mut world, ally, 50);
    let before = health_of(&world, ally);
    let slowed_before = world.stats.get(foe).expect("derived").move_speed;
    assert!(world.cast_spell(
        mage,
        NeutralAbility::SnowballShot,
        1,
        Target::Unit(wire_id(foe))
    ));
    for _ in 0..20 {
        world.step();
        if spell_on(&world, foe, NeutralAbility::SnowballShot).is_some() {
            break;
        }
    }
    world.ensure_stats(foe);
    let slowed = world.stats.get(foe).expect("derived").move_speed;
    assert_eq!(slowed_before, Fixed::from_int(305));
    assert_eq!(
        slowed,
        Fixed::from_int(100),
        "slow 100: down to Dota's speed floor"
    );
    for _ in 0..ticks_of_ms(300) {
        world.step();
    }
    assert_eq!(
        health_of(&world, ally) - before,
        70,
        "an ally is healed by the shot's damage (the first level's 70)"
    );
    for _ in 0..ticks_of_ms(1000) + 4 * ticks_of_ms(300) {
        world.step();
    }
    assert!(spell_on(&world, foe, NeutralAbility::SnowballShot).is_none());
}

#[test]
fn a_snowball_shot_picks_among_the_units_in_range_at_random_and_the_same_match_picks_the_same() {
    let run = || {
        let mut world = day();
        let mage = world.spawn_neutral(NeutralKind::WarpineRaider, CAMP, 1, 0);
        let facing = world.transform.get(mage).expect("placed").facing;
        let first = bystander(&mut world, point_ahead(CAMP, facing, rules::units(570)));
        let aside = [Vec2::from_ints(0, 200), Vec2::from_ints(0, -200)];
        let others = aside.map(|aside| {
            bystander(
                &mut world,
                point_ahead(CAMP, facing, rules::units(570)) + aside,
            )
        });
        world.settle();
        // The twelve bounces of the fourth level.
        assert!(world.cast_spell(
            mage,
            NeutralAbility::SnowballShot,
            4,
            Target::Unit(wire_id(first))
        ));
        let hits = shot_hits(
            &mut world,
            mage,
            None,
            &[first, others[0], others[1]],
            12 * ticks_of_ms(300) + 20,
        );
        (
            hits,
            [wire_id(first), wire_id(others[0]), wire_id(others[1])],
        )
    };
    let (hits, heroes) = run();
    assert_eq!(hits.len(), 13);
    assert!(
        hits.windows(2).all(|pair| pair[0].1 != pair[1].1),
        "never twice running on one unit"
    );
    for hero in heroes {
        assert!(hits.iter().any(|(_, who)| *who == hero), "{hero:?} is hit");
    }
    assert_eq!(run().0, hits, "the same match draws the same bounces");
}

#[test]
fn a_roused_frostmage_throws_its_snowball_at_a_hero_in_reach() {
    let mut world = day();
    let mage = world.spawn_neutral(NeutralKind::OdobenusFrostmage, CAMP, 1, 0);
    let facing = world.transform.get(mage).expect("placed").facing;
    let hero = bystander(&mut world, point_ahead(CAMP, facing, rules::units(400)));
    world.settle();
    stage_neutral_cast_roll(&mut world, 0..25);
    rouse(&mut world, mage, hero);
    assert!(until_cast(
        &mut world,
        mage,
        NeutralAbility::SnowballShot,
        30
    ));
}

#[test]
fn a_controlled_big_boulder_hits_on_tick_thirty_at_half_cast_range() {
    use bota_proto::{AbilitySlot, Order, Target};

    let (mut world, _) = match_hero();
    let golem = world.spawn_neutral(NeutralKind::MudGolem, CAMP, 1, 0);
    world.set_team(golem, Team::Radiant);
    world.owner.insert(golem, SlotId(0));
    world.neutral_ai.remove(golem);
    let ability = NeutralAbility::HurlBigBoulder;
    let slot = world
        .abilities
        .get(golem)
        .expect("the golem has abilities")
        .slots
        .iter()
        .position(|state| state.id == ability.id())
        .expect("the golem has Hurl Big Boulder");
    let aim = CAMP + Vec2::from_ints(400, 0);
    let target = world.spawn_unit(&bota_core::MELEE_CREEP, Team::Dire, aim);
    world.set_order(target, UnitOrder::Stand);
    world.settle();
    advance_validated(
        &mut world,
        Some(golem),
        Order::Cast {
            slot: AbilitySlot(slot as u8),
            target: Target::Pos(aim),
        },
    );
    assert!(until_cast(&mut world, golem, ability, ticks_of_ms(1100)));
    run(&mut world, 29);
    assert!(!carries(&world, target, ModifierKind::Stunned));
    world.step();
    assert!(carries(&world, target, ModifierKind::Stunned));
    assert!(world.boulder.is_empty());
}

#[test]
fn a_controlled_shockwave_travels_1100_units_and_hits_a_hero_once() {
    use bota_proto::{AbilitySlot, Order, Target};

    let (mut world, _) = match_hero();
    let satyr = world.spawn_neutral(NeutralKind::SatyrHellcaller, CAMP, 1, 0);
    world.set_team(satyr, Team::Radiant);
    world.owner.insert(satyr, SlotId(0));
    world.neutral_ai.remove(satyr);
    let near = world.spawn_hero(
        Team::Dire,
        CAMP + Vec2::from_ints(700, 0),
        SlotId(1),
        HeroId::SHADOW_FIEND,
    );
    let far = world.spawn_hero(
        Team::Dire,
        CAMP + Vec2::from_ints(1350, 0),
        SlotId(2),
        HeroId::SHADOW_FIEND,
    );
    for hero in [near, far] {
        world.set_order(hero, UnitOrder::Stand);
    }
    world.settle();
    let ability = NeutralAbility::Shockwave;
    let slot = world
        .abilities
        .get(satyr)
        .expect("the satyr has abilities")
        .slots
        .iter()
        .position(|state| state.id == ability.id())
        .expect("the satyr has Shockwave");
    advance_validated(
        &mut world,
        Some(satyr),
        Order::Cast {
            slot: AbilitySlot(slot as u8),
            target: Target::Pos(CAMP + Vec2::from_ints(400, 0)),
        },
    );
    assert!(until_cast(&mut world, satyr, ability, ticks_of_ms(650)));
    let inflictor = Some(Inflictor::Ability(ability.id()));
    let mut hits = Vec::new();
    for elapsed in 1..=37 {
        for event in world.step() {
            if let EventKind::Damaged {
                target: hit,
                amount,
                kind: DamageKind::Magical,
                inflictor: from,
                ..
            } = event.kind()
                && from == inflictor
            {
                hits.push((hit, amount));
            }
        }
        let flies = world
            .view_full()
            .projectiles
            .iter()
            .any(|shot| shot.inflictor == inflictor);
        assert_eq!(flies, elapsed < 37, "flight tick {elapsed}");
    }
    assert_eq!(hits.len(), 1);
    assert_eq!(hits[0].0, wire_id(near));
    // 110 magical through Shadow Fiend's 27 % resistance: 80.3, reported 81.
    assert_eq!(hits[0].1, 81, "110 magical damage after resistance");
}

#[test]
fn a_wild_satyr_tormenter_can_cast_shockwave_on_the_hero_it_fights() {
    let mut world = day();
    let satyr = world.spawn_neutral(NeutralKind::SatyrHellcaller, CAMP, 1, 0);
    let hero = bystander(&mut world, CAMP + Vec2::from_ints(350, 0));
    world.settle();
    rouse(&mut world, satyr, hero);
    assert!(until_cast(
        &mut world,
        satyr,
        NeutralAbility::Shockwave,
        60 * rules::TICKS_PER_SECOND
    ));
}

#[test]
fn radigull_eggs_explode_after_75_ticks_and_only_while_intact() {
    let mut world = day();
    let ability = NeutralAbility::Eggstremism;
    let radigull = world.spawn_neutral(NeutralKind::Radigull, CAMP, u8::MAX, 0);
    let hero = seated_hero(&mut world, CAMP + Vec2::from_ints(310, 0), HeroId::PUDGE);
    world.neutral_ai.remove(radigull);
    world.set_order(radigull, UnitOrder::Stand);
    world.settle();

    assert!(world.cast_spell(radigull, ability, 1, Target::Unit(wire_id(hero))));
    let fuse = world.tick + 75;
    let eggs: Vec<_> = world
        .timed_summons
        .iter()
        .map(|summon| summon.entity)
        .collect();
    assert_eq!(eggs.len(), 2);
    run(&mut world, 9);
    attack_click(&mut world, eggs[0]);
    for _ in 0..40 {
        if !world.alive(eggs[0]) {
            break;
        }
        world.step();
    }
    assert!(!world.alive(eggs[0]), "an attack destroys the egg");
    world.set_order(hero, UnitOrder::Stand);
    assert!(world.alive(eggs[1]));
    let before = world.health.get(hero).unwrap().hp;
    let ticks_before_fuse = fuse - world.tick - 1;
    run(&mut world, ticks_before_fuse);
    assert!(world.alive(eggs[1]));
    assert_eq!(world.health.get(hero).unwrap().hp, before);

    let damage = world
        .step()
        .into_iter()
        .filter(|event| {
            matches!(event.kind(), EventKind::Damaged {
            target, inflictor: Some(Inflictor::Ability(id)), ..
        } if target == wire_id(hero) && id == ability.id())
        })
        .count();
    assert!(!world.alive(eggs[1]));
    assert_eq!(damage, 1);
    assert!(world.silenced(hero));
}

#[test]
fn controlled_radigull_can_cast_eggstremism_at_a_point() {
    let mut world = day();
    seated_hero(&mut world, CAMP + Vec2::from_ints(-300, 0), HeroId::PUDGE);
    let radigull = world.spawn_neutral(NeutralKind::Radigull, CAMP, u8::MAX, 0);
    world.neutral_ai.remove(radigull);
    world.set_team(radigull, Team::Radiant);
    world.owner.insert(radigull, SlotId(0));
    world.settle();

    let point = CAMP + Vec2::from_ints(310, 0);
    advance_validated(
        &mut world,
        Some(radigull),
        bota_proto::Order::Cast {
            slot: bota_proto::AbilitySlot(0),
            target: Target::Pos(point),
        },
    );
    assert!(until_cast(
        &mut world,
        radigull,
        NeutralAbility::Eggstremism,
        30
    ));
    assert_eq!(world.timed_summons.len(), 2);
}

#[test]
fn radigull_egg_blasts_use_the_casters_area_bonus() {
    for widened in [false, true] {
        let mut world = day();
        let radigull = world.spawn_neutral(NeutralKind::Radigull, CAMP, u8::MAX, 0);
        world.neutral_ai.remove(radigull);
        world.set_order(radigull, UnitOrder::Stand);
        if widened {
            world.inventory.insert(
                radigull,
                crate::game::Inventory::empty(rules::INVENTORY_SLOTS),
            );
            super::hero_harness::give_item(
                &mut world,
                radigull,
                SlotId(0),
                bota_proto::ItemId::CHASM_STONE,
            );
        }
        world.settle();
        let ability = NeutralAbility::Eggstremism;
        assert!(world.cast_spell(
            radigull,
            ability,
            1,
            Target::Pos(CAMP + Vec2::from_ints(310, 0))
        ));
        let egg = world.timed_summons[0].entity;
        let at = world.pos(egg).unwrap() + Vec2::from_ints(175, 0);
        let hero = bystander(&mut world, at);
        world.settle();
        let before = health_of(&world, hero);
        run(&mut world, 75);
        assert_eq!(health_of(&world, hero) < before, widened);
    }
}

#[test]
fn thunderhide_slam_slows_heroes_and_creeps_for_sixty_ticks() {
    let mut world = day();
    let caster = world.spawn_neutral(NeutralKind::BigThunderLizard, CAMP, 1, 0);
    let hero = bystander(&mut world, CAMP + Vec2::from_ints(80, 50));
    let creep = world.spawn_unit(
        &bota_core::MELEE_CREEP,
        Team::Radiant,
        CAMP + Vec2::from_ints(80, -50),
    );
    world.settle();
    let slam = NeutralAbility::Slam;
    assert!(world.cast_spell(caster, slam, 1, Target::None));

    for unit in [hero, creep] {
        let slow = world
            .modifiers
            .get(unit)
            .unwrap()
            .active()
            .find(|m| m.inflictor == Some(Inflictor::Ability(slam.id())))
            .unwrap();
        assert_eq!(slow.ticks_left, Some(60));
    }
}

mod doom_egg_radius_snapshots_at_lay {
    //! Dota 7.42a (build 6997) measurement: the +40 Chasm Stone radius is captured when eggs are laid.
    use crate::game::{Entity, ItemStack, World};
    use bota_core::{MELEE_CREEP, NeutralAbility, UnitDef};
    use bota_proto::{Fixed, HeroId, ItemId, SlotId, Target, Team, Vec2};

    const PROBE: UnitDef = UnitDef {
        bound: 0,
        move_speed: 0,
        damage: 0,
        damage_spread: 0,
        magic_resist_pct: 0,
        hp_regen: Fixed::ZERO,
        ..MELEE_CREEP
    };

    fn set_chasm(world: &mut World, doom: Entity, active: bool) {
        world.inventory.get_mut(doom).unwrap().slots[0] =
            active.then(|| ItemStack::granted(ItemId::CHASM_STONE, SlotId(0), world.tick, 1));
        world.settle();
        assert_eq!(
            world.stats.get(doom).unwrap().aoe_bonus,
            if active { 40 } else { 0 }
        );
    }

    fn damage(chasm_when_laid: bool, chasm_when_detonated: bool) -> i32 {
        let mut world = World::new();
        world.creeps_halted = true;
        world.all_vision = true;
        let caster = world.spawn_hero(
            Team::Radiant,
            Vec2::from_ints(5000, 5000),
            SlotId(0),
            HeroId::DOOM_BRINGER,
        );
        world.put_modifier(
            caster,
            crate::game::Modifier::new(bota_core::ModifierKind::Disarmed, None, None, Some(120)),
        );
        set_chasm(&mut world, caster, chasm_when_laid);
        let ability = NeutralAbility::Eggstremism;
        assert!(world.cast_spell(caster, ability, 1, Target::Pos(Vec2::from_ints(5300, 5000))));
        let mut eggs: Vec<_> = world
            .timed_summons
            .iter()
            .filter(|egg| egg.owner == caster && egg.ability == ability.id())
            .map(|egg| world.transform.get(egg.entity).unwrap().pos)
            .collect();
        assert_eq!(eggs.len(), 2);
        eggs.sort_by_key(|point| point.y.raw);
        let probe_at = eggs[0] - Vec2::from_ints(0, 175);
        let probe = world.spawn_creep(&PROBE, Team::Dire, probe_at, 0, 0);
        world.settle();
        assert_eq!(world.transform.get(probe).unwrap().pos, probe_at);
        let full = world.health.get(probe).unwrap().hp;
        for _ in 0..15 {
            world.step();
        }
        set_chasm(&mut world, caster, chasm_when_detonated);
        for _ in 0..65 {
            world.step();
        }
        (full - world.health.get(probe).unwrap().hp).to_int()
    }

    #[test]
    fn constant_chasm_stone_has_the_expected_175_unit_reach() {
        assert_eq!((damage(false, false), damage(true, true)), (0, 125));
    }

    #[test]
    fn egg_radius_tracks_chasm_stone_at_lay_even_if_inventory_changes_before_fuse() {
        assert_eq!((damage(true, false), damage(false, true)), (125, 0));
    }
}

mod searing_swoop {
    //! The Black Dragon's Searing Swoop at Dota 7.42: a 0.6-second cast point wild and 0.3
    //! owned, a 1.9-second loop 800 units out and 400 across, and a trail of fires 150 round
    //! burning 65/75/85/85 a second for 5/6/7/9 seconds.
    use super::{CAMP, bystander, day, rouse, until_cast};
    use crate::game::tests::support::*;
    use crate::game::{ActionPhase, ActionState, Entity, SwoopFire, World, wire_id};
    use bota_core::{MELEE_CREEP, ModifierKind, NeutralAbility, NeutralKind, UnitDef, ticks_of_ms};
    use bota_proto::{AbilitySlot, Fixed, Order, SlotId, Target, Team, Vec2};

    const SWOOP: NeutralAbility = NeutralAbility::SearingSwoop;

    /// A still target that takes spell damage whole: no magic resistance, no regeneration.
    const PROBE: UnitDef = UnitDef {
        bound: 0,
        move_speed: 0,
        damage: 0,
        damage_spread: 0,
        magic_resist_pct: 0,
        hp_regen: Fixed::ZERO,
        max_hp: 5000,
        ..MELEE_CREEP
    };

    /// A Black Dragon the player at seat 0 controls, at the camp, its Searing Swoop at `level`;
    /// and the swoop's slot.
    fn owned_dragon(level: u8) -> (World, Entity, AbilitySlot) {
        let (mut world, _) = match_hero();
        world.creeps_halted = true;
        let dragon = world.spawn_neutral(NeutralKind::BlackDragon, CAMP, 1, 0);
        world.set_team(dragon, Team::Radiant);
        world.owner.insert(dragon, SlotId(0));
        world.neutral_ai.remove(dragon);
        let book = world.abilities.get_mut(dragon).expect("a book");
        let slot = book
            .slots
            .iter()
            .position(|state| state.id == SWOOP.id())
            .expect("it carries Searing Swoop");
        book.slots[slot].level = level;
        world.settle();
        (world, dragon, AbilitySlot(slot as u8))
    }

    /// Orders the swoop at a spot east of the dragon and runs to the tick it goes off: answers
    /// how many ticks that took.
    fn swoop_east(world: &mut World, dragon: Entity, slot: AbilitySlot) -> u32 {
        let target = Target::Pos(CAMP + Vec2::from_ints(900, 0));
        advance_validated(world, Some(dragon), Order::Cast { slot, target });
        let mut ticks = 0;
        while !until_cast(world, dragon, SWOOP, 1) {
            ticks += 1;
            assert!(ticks < 60, "the swoop never went off");
        }
        ticks + 1
    }

    fn fires(world: &World) -> Vec<SwoopFire> {
        world
            .owned_effects
            .records
            .searing_swoops
            .iter()
            .flat_map(|swoop| swoop.fires.iter().copied())
            .collect()
    }

    /// Raw health a probe loses each tick over `ticks` ticks, the ticks it loses none left out.
    fn burns_of(world: &mut World, probe: Entity, ticks: u32) -> Vec<i32> {
        let mut burns = Vec::new();
        for _ in 0..ticks {
            let before = world.health.get(probe).expect("alive").hp;
            world.step();
            let lost = before - world.health.get(probe).expect("alive").hp;
            if lost > Fixed::ZERO {
                burns.push(lost.raw);
            }
        }
        burns
    }

    #[test]
    fn a_player_controlled_black_dragon_swoops_after_its_point_three_second_cast_point() {
        let (mut world, dragon, slot) = owned_dragon(1);
        let target = Target::Pos(CAMP + Vec2::from_ints(900, 0));
        advance_validated(&mut world, Some(dragon), Order::Cast { slot, target });
        let view = world.view(Team::Radiant);
        let cast = view
            .unit(wire_id(dragon))
            .expect("visible dragon")
            .cast
            .expect("projected windup");
        assert_eq!(cast.ability, Some(SWOOP.id()));
        assert_eq!(cast.goes_off_in, ticks_of_ms(300));
        assert!(!until_cast(&mut world, dragon, SWOOP, ticks_of_ms(300) - 1));
        assert!(
            until_cast(&mut world, dragon, SWOOP, 1),
            "it rises at 0.3 s"
        );
        assert!(world.is_searing_swooping(dragon));
    }

    #[test]
    fn a_wild_black_dragon_swoops_at_what_it_fights_after_its_point_six_second_cast_point() {
        let mut world = day();
        let dragon = world.spawn_neutral(NeutralKind::BlackDragon, CAMP, 1, 0);
        let hero = bystander(&mut world, CAMP + Vec2::from_ints(500, 0));
        world.settle();
        rouse(&mut world, dragon, hero);
        // It tries at a 60% chance and waits eight seconds after a miss; the match is seeded.
        let mut windup = None;
        for _ in 0..16 * ticks_of_ms(8000) {
            let casting = matches!(
                world.action.get(dragon).map(|action| action.state),
                Some(ActionState::CastAbility { slot, phase: ActionPhase::Before { .. }, .. })
                    if world.ability_in(dragon, slot) == SWOOP.id()
            );
            if casting {
                windup = world
                    .view_full()
                    .unit(wire_id(dragon))
                    .and_then(|unit| unit.cast);
                break;
            }
            world.step();
        }
        let windup = windup.expect("the dragon began a swoop");
        assert_eq!(windup.ability, Some(SWOOP.id()));
        assert_eq!(
            windup.goes_off_in,
            ticks_of_ms(600),
            "a neutral's cast point"
        );
        assert!(until_cast(&mut world, dragon, SWOOP, ticks_of_ms(600)));
        assert!(world.is_searing_swooping(dragon));
    }

    #[test]
    fn searing_swoop_flies_an_800_by_400_loop_in_1_9_seconds_and_lands_where_it_rose() {
        let (mut world, dragon, slot) = owned_dragon(1);
        swoop_east(&mut world, dragon, slot);
        let origin = world.pos(dragon).expect("placed");
        let (mut far, mut side, mut flown) = (Fixed::ZERO, Fixed::ZERO, 0);
        while world.is_searing_swooping(dragon) {
            world.step();
            flown += 1;
            let at = world.pos(dragon).expect("placed") - origin;
            far = far.max(at.x);
            side = side.max(at.y.abs());
            assert!(flown <= 60, "the loop never ends");
        }
        assert_eq!(flown, ticks_of_ms(1900), "1.9 seconds");
        // Out and back at an even turn, sampled each tick: the farthest point reached is the one
        // half a tick off the half-turn, the widest the one a quarter-turn and a half tick off.
        let turn = |tick: f64| 2.0 * std::f64::consts::PI * tick / 57.0;
        let farthest = (0..=57).map(|t| 400.0 * (1.0 - turn(f64::from(t)).cos()));
        let widest = (0..=57).map(|t| 200.0 * turn(f64::from(t)).sin().abs());
        let to_float = |value: Fixed| f64::from(value.raw) / f64::from(Fixed::ONE.raw);
        assert!(
            (to_float(far) - farthest.fold(0.0, f64::max)).abs() < 0.01,
            "800 out along the aim: {far}"
        );
        assert!(
            (to_float(side) - widest.fold(0.0, f64::max)).abs() < 0.01,
            "half of 400 to one side: {side}"
        );
        let back = world.pos(dragon).expect("placed") - origin;
        assert_eq!(back, Vec2::ZERO, "it lands where it rose");
    }

    #[test]
    fn searing_swoop_drops_nine_fires_round_its_loop_the_first_150_ahead_of_where_it_rose() {
        let (mut world, dragon, slot) = owned_dragon(1);
        swoop_east(&mut world, dragon, slot);
        world.step();
        let risen = world.pos(dragon).expect("placed");
        let first = fires(&world);
        assert_eq!(first.len(), 1, "a fire as it rises");
        let ahead = bota_core::isqrt64(first[0].at.distance_squared(risen));
        assert!(
            ahead.abs_diff(150 * 65_536) <= 65,
            "150 ahead of its first step: {ahead} raw"
        );
        run(&mut world, ticks_of_ms(1900));
        assert_eq!(fires(&world).len(), 9, "a fire each 225 units of some 1940");
        let shown = world
            .view_full()
            .ground_zones
            .iter()
            .filter(|zone| zone.ability == SWOOP.id() && zone.radius == 150)
            .count();
        assert_eq!(shown, 9, "each fire is shown as a ground zone of the spell");
        let radius = world
            .owned_effects
            .records
            .searing_swoops
            .iter()
            .next()
            .unwrap()
            .fire_radius;
        assert_eq!(radius, Fixed::from_int(150));
    }

    #[test]
    fn searing_swoop_burns_65_75_85_85_a_second_for_5_6_7_9_seconds() {
        for (level, dps, seconds) in [(1, 65, 5), (2, 75, 6), (3, 85, 7), (4, 85, 9)] {
            let (mut world, dragon, slot) = owned_dragon(level);
            swoop_east(&mut world, dragon, slot);
            put_on(
                &mut world,
                dragon,
                ModifierKind::Disarmed,
                ticks_of_ms(20_000),
            );
            world.step();
            let first = fires(&world)[0].at;
            let probe = world.spawn_creep(&PROBE, Team::Dire, first, 0, 0);
            let burns = burns_of(&mut world, probe, ticks_of_ms(10_000));
            let half_second = Fixed::from_int(dps).raw / 2;
            assert_eq!(
                burns,
                vec![half_second; 2 * seconds],
                "level {level}: {dps} a second, every half second, for {seconds} seconds"
            );
        }
    }

    #[test]
    fn a_foe_in_two_fires_of_one_trail_burns_once_a_half_second() {
        let (mut world, dragon, slot) = owned_dragon(1);
        swoop_east(&mut world, dragon, slot);
        run(&mut world, ticks_of_ms(1900));
        let fires = fires(&world);
        let between = Vec2 {
            x: Fixed {
                raw: (fires[3].at.x.raw + fires[4].at.x.raw) / 2,
            },
            y: Fixed {
                raw: (fires[3].at.y.raw + fires[4].at.y.raw) / 2,
            },
        };
        let reach = Fixed::from_int(150);
        assert!(between.within(fires[3].at, reach) && between.within(fires[4].at, reach));
        put_on(
            &mut world,
            dragon,
            ModifierKind::Disarmed,
            ticks_of_ms(20_000),
        );
        let probe = world.spawn_creep(&PROBE, Team::Dire, between, 0, 0);
        let burns = burns_of(&mut world, probe, ticks_of_ms(2000));
        assert_eq!(burns, vec![Fixed::from_int(65).raw / 2; 4]);
    }

    #[test]
    fn a_stun_ends_the_swoop_where_the_dragon_is_and_its_fires_burn_on() {
        let (mut world, dragon, slot) = owned_dragon(1);
        swoop_east(&mut world, dragon, slot);
        run(&mut world, 20);
        put_on(&mut world, dragon, ModifierKind::Stunned, 30);
        world.step();
        assert!(
            !world.is_searing_swooping(dragon),
            "a disable ends the flight"
        );
        let stopped = world.pos(dragon).expect("placed");
        let dropped = fires(&world).len();
        // A fire each 225 units of the loop: the dragon has flown some 725 of it, so the fires
        // at 0, 225, 450 and 675 are down.
        assert_eq!(dropped, 4, "{dropped} fires before the stun");
        run(&mut world, 30);
        assert_eq!(
            world.pos(dragon),
            Some(stopped),
            "it stays where it was stopped"
        );
        assert_eq!(fires(&world).len(), dropped, "and drops no more");
        assert!(
            !world.owned_effects.records.searing_swoops.is_empty(),
            "its fires burn on"
        );
    }

    fn assert_controlled_wildkin_tornado_cleanup(
        world: &mut World,
        hero: Entity,
        wildkin: Entity,
        spec: crate::game::PersuasionSpec,
    ) -> Entity {
        let tornado_pos = CAMP + Vec2::from_ints(400, 0);
        assert!(world.cast_spell(
            wildkin,
            NeutralAbility::Tornado,
            1,
            Target::Pos(tornado_pos)
        ));
        let tornado = world
            .entities
            .iter()
            .find(|&e| world.neutral.get(e) == Some(&NeutralKind::WildkinTornado))
            .expect("controlled Wildkin must spawn Tornado");
        assert_eq!(world.team.get(tornado), Some(&Team::Radiant));
        assert_eq!(world.owner.get(tornado), Some(&SlotId(0)));

        let dire_hero = seat_hero(world, 1, Team::Dire, CAMP + Vec2::from_ints(500, 0));
        world.settle();
        assert!(world.persuade_unit(dire_hero, wildkin, spec));
        assert!(!world.entities.contains(tornado));

        assert!(world.cast_spell(
            wildkin,
            NeutralAbility::Tornado,
            1,
            Target::Pos(tornado_pos)
        ));
        let dire_tornado = world
            .entities
            .iter()
            .find(|&e| world.neutral.get(e) == Some(&NeutralKind::WildkinTornado))
            .expect("Dire Wildkin must spawn Tornado");
        world.kill_by_hp_removal(hero, wildkin);
        assert!(!world.entities.contains(dire_tornado));
        dire_hero
    }

    #[test]
    fn controlled_raise_dead_tornado_and_shard_split_inherit_owner_and_cleanup_on_death_or_side_change()
     {
        let mut world = day();
        let hero = seat_hero(&mut world, 0, Team::Radiant, CAMP);
        let summoner = world.spawn_neutral(
            NeutralKind::DarkTrollWarlord,
            CAMP + Vec2::from_ints(150, 0),
            1,
            0,
        );
        let wildkin = world.spawn_neutral(
            NeutralKind::EnragedWildkin,
            CAMP + Vec2::from_ints(250, 0),
            1,
            0,
        );
        let golem =
            world.spawn_neutral(NeutralKind::MudGolem, CAMP + Vec2::from_ints(350, 0), 1, 0);
        world.settle();

        let spec = crate::game::PersuasionSpec {
            family: bota_proto::AbilityId::HOLY_PERSUASION,
            quota: 4,
            hp_floor: Some(1000),
            max_hp: Some(1000),
        };
        assert!(world.persuade_unit(hero, summoner, spec));
        assert!(world.persuade_unit(hero, wildkin, spec));
        assert!(world.dominate_unit(hero, bota_proto::ItemId::HELM_OF_THE_OVERLORD, true, golem));
        assert!(
            !world.camp_home.contains(summoner)
                && !world.camp_home.contains(wildkin)
                && !world.camp_home.contains(golem)
        );

        assert!(world.cast_spell(summoner, NeutralAbility::RaiseDead, 1, Target::None));
        let skeletons: Vec<Entity> = world
            .entities
            .iter()
            .filter(|&e| world.neutral.get(e) == Some(&NeutralKind::SkeletonWarrior))
            .collect();
        assert_eq!(skeletons.len(), 3);
        for sk in skeletons {
            assert_eq!(world.team.get(sk), Some(&Team::Radiant));
            assert_eq!(world.owner.get(sk), Some(&SlotId(0)));
        }

        let dire_hero = assert_controlled_wildkin_tornado_cleanup(&mut world, hero, wildkin, spec);
        world.kill_by_hp_removal(dire_hero, golem);
        let shards: Vec<Entity> = world
            .entities
            .iter()
            .filter(|&e| world.neutral.get(e) == Some(&NeutralKind::MudGolemSplit))
            .collect();
        assert_eq!(shards.len(), 2);
        for shard in shards {
            assert_eq!(world.team.get(shard), Some(&Team::Radiant));
            assert_eq!(world.owner.get(shard), Some(&SlotId(0)));
        }
    }

    #[test]
    fn shared_neutral_cooldown_only_holds_wild_neutrals() {
        let mut world = day();
        let radiant_hero = seat_hero(&mut world, 0, Team::Radiant, CAMP);
        let golem_radiant_a =
            world.spawn_neutral(NeutralKind::MudGolem, CAMP + Vec2::from_ints(100, 0), 1, 0);
        let golem_radiant_b =
            world.spawn_neutral(NeutralKind::MudGolem, CAMP + Vec2::from_ints(200, 0), 1, 0);
        let golem_wild =
            world.spawn_neutral(NeutralKind::MudGolem, CAMP + Vec2::from_ints(300, 0), 1, 0);
        let other_wild =
            world.spawn_neutral(NeutralKind::MudGolem, CAMP + Vec2::from_ints(350, 0), 1, 0);
        let foe_pos = CAMP + Vec2::from_ints(450, 0);
        let _foe = seat_hero(&mut world, 1, Team::Dire, foe_pos);
        world.settle();

        let spec = crate::game::PersuasionSpec {
            family: bota_proto::AbilityId::HOLY_PERSUASION,
            quota: 4,
            hp_floor: Some(1000),
            max_hp: Some(1000),
        };
        assert!(world.persuade_unit(radiant_hero, golem_radiant_a, spec));
        assert!(world.persuade_unit(radiant_hero, golem_radiant_b, spec));

        assert!(world.cast_spell(
            golem_radiant_a,
            NeutralAbility::HurlBigBoulder,
            1,
            Target::Pos(foe_pos),
        ));

        let boulder_cd = |w: &World, unit: Entity| {
            w.abilities
                .get(unit)
                .unwrap()
                .slots
                .iter()
                .find(|s| s.id == NeutralAbility::HurlBigBoulder.id())
                .unwrap()
                .cooldown
        };
        assert_eq!(
            boulder_cd(&world, golem_radiant_b),
            0,
            "player-controlled Mud Golems keep independent cooldowns"
        );
        assert_eq!(
            boulder_cd(&world, golem_wild),
            0,
            "a player-controlled cast leaves the wild golem ready"
        );
        assert!(world.cast_spell(
            golem_wild,
            NeutralAbility::HurlBigBoulder,
            1,
            Target::Pos(foe_pos)
        ));
        assert_eq!(
            boulder_cd(&world, other_wild),
            ticks_of_ms(5000),
            "the other wild golem holds off for the shared five seconds"
        );
        assert_eq!(boulder_cd(&world, golem_radiant_b), 0);
    }

    #[test]
    fn capturing_wildkin_with_active_tornado_awards_camp_madstone_and_timed_expiry_cleans_tornado()
    {
        let mut world = World::on_map(bota_core::map_of(bota_proto::MapId(0)));
        world.tick = world.schedule().horn + 6 * 60 * bota_core::rules::TICKS_PER_SECOND;
        let hero = seat_hero(&mut world, 0, Team::Radiant, CAMP);
        world.init_neutral_crafting(true);
        let wildkin = world.spawn_neutral_home(
            NeutralKind::EnragedWildkin,
            CAMP + Vec2::from_ints(150, 0),
            Some(0),
            0,
        );
        world.settle();
        let tornado_pos = CAMP + Vec2::from_ints(300, 0);
        assert!(world.cast_spell(
            wildkin,
            NeutralAbility::Tornado,
            1,
            Target::Pos(tornado_pos)
        ));
        let wild_tornado = world
            .entities
            .iter()
            .find(|&e| world.neutral.get(e) == Some(&NeutralKind::WildkinTornado))
            .expect("wild Tornado");

        let madstone_before = world.neutral_crafting.seats[0].madstone;
        assert!(world.cast_enchant(hero, 3, Target::Unit(crate::game::wire_id(wildkin))));
        assert!(!world.entities.contains(wild_tornado));
        assert_eq!(
            world.neutral_crafting.seats[0].madstone,
            madstone_before + 2,
            "capturing a Wildkin with an active Tornado must still award camp-clear Madstone: 2 to the collector"
        );

        assert!(world.cast_spell(
            wildkin,
            NeutralAbility::Tornado,
            1,
            Target::Pos(tornado_pos)
        ));
        let timed_tornado = world
            .entities
            .iter()
            .find(|&e| world.neutral.get(e) == Some(&NeutralKind::WildkinTornado))
            .expect("controlled Tornado");

        // Refreshing Enchant on an already-allied Enchanted Wildkin preserves its active Tornado.
        assert!(world.cast_enchant(hero, 3, Target::Unit(crate::game::wire_id(wildkin))));
        assert!(
            world.entities.contains(timed_tornado),
            "refreshing Enchant on an allied Wildkin must preserve its active Tornado"
        );

        world.give_timed_life(wildkin, 1, (Some(hero), None));
        world.step();
        world.step();
        assert!(!world.entities.contains(wildkin));
        assert!(
            !world.entities.contains(timed_tornado),
            "Tornado must despawn when its Wildkin caster expires via TimedLife"
        );
    }
}

/// A spell shield a hero a Shard Golem hurls its boulder at may hold.
#[derive(Clone, Copy, Debug)]
enum Shield {
    CarriedLinkens,
    TransferredLinkens,
    Counterspell,
}

/// A hero under 300 health holding `shield`, after a roused Shard Golem's boulder has had time
/// to land on it: the world, the hero and whether a blow of the boulder struck it.
fn a_boulder_hurled_at(shield: Shield) -> (World, Entity, bool, Option<u32>) {
    let mut world = day();
    let golem = world.spawn_neutral(NeutralKind::MudGolemSplit, CAMP, 1, 0);
    let hero = bystander(&mut world, CAMP + Vec2::from_ints(300, 0));
    match shield {
        Shield::CarriedLinkens => {
            hand_item(&mut world, hero, bota_proto::ItemId::LINKENS_SPHERE, 0)
        }
        Shield::TransferredLinkens => put_on(&mut world, hero, ModifierKind::SpellBlock, 300),
        Shield::Counterspell => put_on(
            &mut world,
            hero,
            ModifierKind::StatMod {
                effect: EffectId::COUNTERSPELL,
                stackable: false,
                delta: bota_core::StatDelta::ZERO,
                flags: bota_core::ModFlags::NONE,
            },
            300,
        ),
    }
    world.settle();
    set_health_pct(&mut world, hero, 30);
    rouse(&mut world, golem, hero);
    assert!(until_cast(
        &mut world,
        golem,
        NeutralAbility::HurlBoulder,
        ticks_of_ms(4500)
    ));
    let boulder = Some(Inflictor::Ability(NeutralAbility::HurlBoulder.id()));
    let mut struck = false;
    let mut sphere_cooldown = None;
    for _ in 0..ticks_of_ms(2000) {
        struck |= world.step().iter().any(|event| {
            matches!(event.kind(), EventKind::Damaged { target, inflictor, .. }
                if target == wire_id(hero) && inflictor == boulder)
        });
        // The sphere's cooldown as it first goes on, before any tick has run it down.
        if sphere_cooldown.is_none()
            && let Some(Some(sphere)) = world.inventory.get(hero).map(|bag| &bag.slots[0])
            && sphere.cooldown > 0
        {
            sphere_cooldown = Some(sphere.cooldown);
        }
    }
    (world, hero, struck, sphere_cooldown)
}

#[test]
fn a_hurled_boulder_is_absorbed_by_linkens_sphere_and_counterspell_at_impact() {
    for shield in [
        Shield::CarriedLinkens,
        Shield::TransferredLinkens,
        Shield::Counterspell,
    ] {
        let (world, hero, struck, sphere_cooldown) = a_boulder_hurled_at(shield);
        assert!(!struck, "{shield:?} keeps the boulder's blow off");
        assert!(
            !carries(&world, hero, ModifierKind::Stunned),
            "{shield:?} keeps the stun off"
        );
        match shield {
            Shield::CarriedLinkens => {
                assert_eq!(
                    sphere_cooldown,
                    Some(ticks_of_ms(14_000)),
                    "the carried sphere goes on cooldown"
                );
            }
            Shield::TransferredLinkens => assert!(
                !carries(&world, hero, ModifierKind::SpellBlock),
                "the transferred block is spent"
            ),
            Shield::Counterspell => {}
        }
    }
}

#[test]
fn fell_spirit_vex_silences_on_projectile_impact() {
    let mut world = day();
    let spirit = world.spawn_neutral(NeutralKind::FelBeast, CAMP, 1, 0);
    let hero = bystander(&mut world, CAMP + Vec2::from_ints(400, 0));
    let vex = NeutralAbility::Vex;
    world.settle();
    assert!(world.cast_spell(spirit, vex, 1, Target::Unit(wire_id(hero))));

    for _ in 0..15 {
        assert!(!world.has_effect(hero, EffectId::FEL_BEAST_HAUNT));
        world.step();
    }
    let landed = (0..15).any(|_| {
        world.step().iter().any(|event| {
            matches!(event.kind(), EventKind::Landed { inflictor: Inflictor::Ability(id), .. }
                if id == vex.id())
        })
    });
    assert!(landed);
    assert!(world.has_effect(hero, EffectId::FEL_BEAST_HAUNT));
    assert!(world.silenced(hero));
}
