//! Roshan through the match and order paths.
use super::support::*;
use crate::game::World;
use dotaoss_proto::{MapId, ObjectiveKind, ObjectiveSet};

/// The distance between two positions in raw fixed-point units (1/65536 of a world unit), to
/// compare against Dota's data to fixed-point rounding only: a thousandth of a unit, 65 raw.
fn raw_units_between(from: dotaoss_proto::Vec2, to: dotaoss_proto::Vec2) -> i64 {
    i64::try_from(
        u64::try_from(from.distance_squared(to))
            .expect("a square")
            .isqrt(),
    )
    .expect("a distance on the map")
}

fn match_with_roshan() -> World {
    let mut cfg = config_on(MapId(0));
    cfg.rules.objectives = ObjectiveSet::of(ObjectiveKind::Roshan);
    cfg.rules.runes = dotaoss_proto::RuneSet::NONE;
    let mut world = World::for_match(&crate::KITS, &cfg, cfg.rng());
    world.creeps_halted = true;
    world
}

fn boss(world: &World) -> crate::game::Entity {
    world.lairs[0].unit.expect("Roshan standing")
}

fn roshan_spell_block_slot(world: &World, boss: crate::game::Entity) -> usize {
    world
        .abilities
        .get(boss)
        .expect("book")
        .slots
        .iter()
        .position(|s| s.id == dotaoss_core::NeutralAbility::SpellBlock.id())
        .expect("spell block")
}

#[test]
fn spell_block_absorbs_one_of_simultaneous_zero_damage_bolts_at_impact_even_if_the_caster_died() {
    use dotaoss_core::{ModifierKind, NeutralAbility, NeutralKind};
    use dotaoss_proto::{DamageKind, EventKind, Target, Team, Vec2};
    let mut world = match_with_roshan();
    let boss = boss(&world);
    let at = world.pos(boss).expect("boss");
    let caster = world.spawn_unit(
        NeutralKind::Kobold.def(),
        Team::Radiant,
        at + Vec2::from_ints(400, 0),
    );
    assert!(world.cast_spell(
        caster,
        NeutralAbility::Ensnare,
        1,
        Target::Unit(crate::game::wire_id(boss))
    ));
    assert!(world.cast_spell(
        caster,
        NeutralAbility::Ensnare,
        1,
        Target::Unit(crate::game::wire_id(boss))
    ));
    world.despawn(caster);
    world.settle();
    let mut activations = 0;
    for _ in 0..20 {
        let blocks = world.step().iter().filter(|event|matches!(event.kind(),EventKind::AbilityCast {ability,..} if ability==NeutralAbility::SpellBlock.id())).count();
        if blocks > 0 {
            // roshan_spell_block AbilityCooldown 15 s, started by the block itself.
            assert_eq!(
                world.abilities.get(boss).expect("book").slots
                    [roshan_spell_block_slot(&world, boss)]
                .cooldown,
                15 * 30
            );
        }
        activations += blocks;
    }
    assert_eq!(activations, 1);
    assert!(world.rooted(boss), "the other bolt still roots");
    // A non-targeted spell hit does not consume another ready block.
    let slot = roshan_spell_block_slot(&world, boss);
    world.abilities.get_mut(boss).expect("book").slots[slot].cooldown = 0;
    world.push_hit(
        None,
        boss,
        100,
        DamageKind::Pure,
        Some(dotaoss_proto::Inflictor::Ability(
            dotaoss_proto::AbilityId::RAZE_NEAR,
        )),
    );
    world.step();
    assert_eq!(
        world.abilities.get(boss).expect("book").slots[slot].cooldown,
        0
    );
    put_on(&mut world, boss, ModifierKind::Broken, 100);
    world.settle();
    assert_eq!(
        world
            .stats
            .get(boss)
            .expect("unbreakable resistance")
            .status_resist_bp,
        2500
    );
}

#[test]
fn an_illusion_arrow_keeps_its_attack_classification_after_the_illusion_is_gone() {
    use crate::game::UnitOrder;
    use dotaoss_core::{ModifierKind, Striker, rules};
    use dotaoss_proto::{EventKind, Vec2};
    let mut world = match_with_roshan();
    let boss = boss(&world);
    let hero = world.seats[0].unit.expect("hero");
    let at = world.pos(boss).expect("boss");
    world.transform.get_mut(hero).expect("hero").pos = at + Vec2::from_ints(300, 0);
    world.make_rune_illusions(hero);
    let illusions: Vec<_> = world
        .entities
        .iter()
        .filter(|e| world.illusion.get(*e).is_some())
        .collect();
    let illusion = illusions[0];
    for other in illusions {
        world.set_order(other, UnitOrder::Stand);
    }
    world.set_order(
        illusion,
        UnitOrder::Attack {
            target: boss,
            last_seen: at,
        },
    );
    world.transform.get_mut(hero).expect("hero").pos = world.map.fountains[0];
    put_on(&mut world, boss, ModifierKind::Stunned, 1000);
    world.settle();
    let mut damage = None;
    for _ in 0..90 {
        world.step();
        if let Some(shot) = world
            .entities
            .iter()
            .filter_map(|e| world.projectile.get(e))
            .find(|p| p.source == Some(illusion))
        {
            assert_eq!(shot.striker, Some(Striker::Illusion));
            let stats = world.stats.get(boss).expect("boss");
            damage = Some(
                shot.damage
                    .basis_points(shot.share.0)
                    .mitigate(shot.kind, stats.armor, stats.magic_resist.to_basis_points())
                    .percent(20)
                    .ceil(),
            );
            break;
        }
    }
    let expected = damage.expect("a normal ranged attack was launched");
    world.despawn(illusion);
    for _ in 0..60 {
        if let Some(amount) = world
            .step()
            .into_iter()
            .find_map(|event| match event.kind() {
                EventKind::Damaged { target, amount, .. }
                    if target == crate::game::wire_id(boss) =>
                {
                    Some(amount)
                }
                _ => None,
            })
        {
            assert_eq!(amount, expected);
            assert!(
                world
                    .stats
                    .get(boss)
                    .expect("resistance")
                    .illusion_attack_taken_bp
                    < rules::NOMINAL_BP
            );
            return;
        }
    }
    panic!("the in-flight arrow did not land");
}

fn migrating_boss_on_open_ground() -> (World, crate::game::Entity, crate::game::Entity) {
    use crate::game::{Lair, UnitOrder};
    use dotaoss_core::{LairDef, MAPS, MapDef, NeutralKind, ROSHAN_LAIR, rules};
    use dotaoss_proto::{HeroId, ObjectiveKind, ObjectiveSet, Vec2};
    const LAIR: LairDef = LairDef {
        day: Vec2::from_ints(5000, 5000),
        night: Vec2::from_ints(8000, 5000),
        ..ROSHAN_LAIR
    };
    const MAP: MapDef = MapDef {
        lairs: &[LAIR],
        boss_zones: &[],
        no_wards: &[],
        ..MAPS[1]
    };
    let mut world = World::new(&crate::KITS);
    world.map = &MAP;
    world.creeps_halted = true;
    world.immortal_heroes = true;
    world.objectives = ObjectiveSet::of(ObjectiveKind::Roshan);
    let boss = world.spawn_neutral_home(NeutralKind::Roshan, LAIR.day, None, 0);
    world.lairs.push(Lair {
        unit: Some(boss),
        falls: 0,
        last_killer: None,
        respawn_at: 0,
        home: LAIR.day,
        travelling: false,
        journey: None,
        fell_at: None,
        known_alive: [true, true],
    });
    let hero = seated_hero(
        &mut world,
        LAIR.day + Vec2::from_ints(200, 100),
        HeroId::PUDGE,
    );
    world.set_order(hero, UnitOrder::Stand);
    world.clock_shift.game =
        dotaoss_proto::Ticks::new(world.schedule().horn + 15 * 60 * rules::TICKS_PER_SECOND);
    world.settle();
    (world, boss, hero)
}

#[test]
fn migration_grab_cancellation_before_contact_and_between_contact_and_launch_releases_position_and_facing()
 {
    use crate::game::{PushPhase, UnitOrder};
    use dotaoss_proto::{DamageKind, EventKind, Vec2};
    for age in [5, 24] {
        let (mut world, boss, hero) = migrating_boss_on_open_ground();
        for _ in 0..50 {
            if world
                .push
                .get(hero)
                .is_some_and(|p| matches!(p.phase, PushPhase::Grip { .. }))
            {
                break;
            }
            world.step();
        }
        let start = world.tick;
        let from = world.pos(hero).expect("hero");
        assert!(
            world
                .push
                .get(hero)
                .is_some_and(|p| matches!(p.phase, PushPhase::Grip { .. }))
        );
        let mut magic = 0;
        while world.tick < start + age {
            for e in world.step() {
                if matches!(e.kind(),EventKind::Damaged{target,kind:DamageKind::Magical,..} if target==crate::game::wire_id(hero))
                {
                    magic += 1;
                }
            }
        }
        world.cancel_action(boss);
        assert!(!world.push.contains(hero));
        assert!(!world.held(hero));
        assert_eq!(magic, usize::from(age >= 23));
        let old_facing = world.transform.get(hero).expect("hero").facing;
        world.set_order(
            hero,
            UnitOrder::Move {
                pos: from + Vec2::from_ints(-300, 300),
            },
        );
        // End the journey so no new grab can obscure the recovery assertion.
        world.lairs[0].travelling = false;
        world.end_journey(boss);
        world.neutral_ai.get_mut(boss).expect("mind").going_home = false;
        world.set_order(boss, UnitOrder::Stand);
        let mut pure = 0;
        for _ in 0..45 {
            for e in world.step() {
                if matches!(e.kind(),EventKind::Damaged{target,kind:DamageKind::Pure,..} if target==crate::game::wire_id(hero))
                {
                    pure += 1;
                }
            }
        }
        assert_eq!(pure, 0);
        // Pudge walks 280 a second, 45 ticks of it: 420 of the 424.26 to the clicked point.
        let walked = raw_units_between(from, world.pos(hero).expect("released"));
        assert!((walked - 420 * 65_536).abs() <= 65, "{walked}");
        assert_ne!(
            world.transform.get(hero).expect("turning again").facing,
            old_facing
        );
    }
}

#[test]
fn migration_contact_cooldown_survives_a_victim_at_the_modifier_capacity() {
    use crate::game::{Modifier, UnitOrder};
    use dotaoss_core::{MELEE_CREEP, ModifierKind, rules};
    use dotaoss_proto::{DamageKind, EffectId, EventKind, Fixed, Team, Vec2};
    const CREEP: dotaoss_core::UnitDef = dotaoss_core::UnitDef {
        max_hp: 5000,
        hp_regen: Fixed::ZERO,
        damage: 0,
        move_speed: 0,
        magic_resist_pct: 0,
        ..MELEE_CREEP
    };
    let (mut world, boss, hero) = migrating_boss_on_open_ground();
    world.transform.get_mut(hero).expect("hero").pos = Vec2::from_ints(5000, 6500);
    let origin = Vec2::from_ints(5000, 5000);
    let victim = world.spawn_unit(&CREEP, Team::Radiant, origin + Vec2::from_ints(50, 0));
    world.set_order(victim, UnitOrder::Stand);
    // Fill the bounded modifier store with independent untimed sources. A controller's
    // own cooldown must not disappear when that unrelated store cannot admit another row.
    for _ in 0..rules::MAX_MODIFIERS_PER_UNIT {
        let source = world.spawn();
        world.put_modifier(
            victim,
            Modifier::new(
                ModifierKind::BonusArmor {
                    armor: Fixed::ZERO,
                    effect: EffectId::FORTIFIED,
                },
                Some(source),
                None,
                None,
            ),
        );
    }
    assert_eq!(
        world.modifiers.get(victim).expect("effects").len(),
        rules::MAX_MODIFIERS_PER_UNIT
    );
    world.settle();
    let mut hits = Vec::new();
    for tick in 1..=65 {
        world.transform.get_mut(boss).expect("boss").pos = origin;
        if !world.push.contains(victim) {
            world.transform.get_mut(victim).expect("victim").pos = origin + Vec2::from_ints(50, 0);
        }
        for event in world.step() {
            if matches!(event.kind(),EventKind::Damaged{target,kind:DamageKind::Magical,..} if target==crate::game::wire_id(victim))
            {
                hits.push(tick);
            }
        }
    }
    assert_eq!(hits, vec![1, 61]);
}

#[test]
fn migration_disables_on_the_tick_before_release_cancel_instead_of_launching() {
    use crate::game::Modifier;
    use dotaoss_core::{Act, ModifierKind, NeutralAbility, Spell};
    use dotaoss_proto::EffectId;
    for disable in [
        ModifierKind::Stunned,
        ModifierKind::Feared,
        ModifierKind::Hexed {
            breaks: false,
            effect: EffectId::LION_VOODOO,
            movespeed: 140,
        },
    ] {
        let (mut world, boss, hero) = migrating_boss_on_open_ground();
        for _ in 0..50 {
            if world.push.contains(hero) {
                break;
            }
            world.step();
        }
        let Spell::Cast {
            act: Act::Grab(spec),
            ..
        } = *NeutralAbility::GrabAndThrow.spell()
        else {
            panic!("Throw");
        };
        run(&mut world, spec.duration - 1);
        assert!(world.is_channelling(boss));
        world.put_modifier(boss, Modifier::new(disable, Some(hero), None, Some(30)));
        world.step();
        assert!(
            !world.push.contains(hero),
            "a new disable must be read before motion advances: {disable:?}"
        );
        assert_eq!(world.journey(boss).map(|(_, _, throws)| throws), Some(0));
        assert!(!world.is_channelling(boss));
    }
}

#[test]
fn migration_simultaneous_landings_keep_every_victim_still_in_both_tick_orders() {
    use crate::game::{Landing, Push, PushPhase, UnitOrder};
    use dotaoss_core::{HERO, ROSHAN};
    use dotaoss_proto::{DamageKind, Fixed, Inflictor, Team, Vec2};
    for backwards in [false, true] {
        let mut world = World::new(&crate::KITS);
        world.creeps_halted = true;
        world.backwards = backwards;
        let source = world.spawn_unit(&ROSHAN, Team::Neutral, Vec2::from_ints(5000, 4000));
        let mut victims = Vec::new();
        for x in [5200, 5300] {
            let at = Vec2::from_ints(x - 100, 5000);
            let aim = Vec2::from_ints(x, 5000);
            let victim = world.spawn_unit(&HERO, Team::Radiant, at);
            world.set_order(
                victim,
                UnitOrder::Move {
                    pos: Vec2::from_ints(6000, 5000),
                },
            );
            world.push.insert(
                victim,
                Push {
                    source,
                    inflictor: Inflictor::Ability(dotaoss_core::NeutralAbility::GrabAndThrow.id()),
                    team: Team::Neutral,
                    aim,
                    speed: Fixed::ZERO,
                    clear: at,
                    effect: None,
                    kind: crate::game::PushKind::Carry,
                    began: world.tick,
                    lasts: 1,
                    landing_tree_radius: 0,
                    phase: PushPhase::Arc {
                        from: at,
                        started: world.tick,
                        duration: 1,
                        height: 0,
                        tree_radius: 0,
                        landing: Some(Landing {
                            damage: 0,
                            health_growth: None,
                            level: 1,
                            kind: DamageKind::Pure,
                            stun: 30,
                            origin: crate::game::CastOrigin::Primary,
                            leap: None,
                            area_radius: 0,
                        }),
                    },
                },
            );
            victims.push((victim, aim));
        }
        world.settle();
        world.step();
        for (victim, aim) in victims {
            assert_eq!(
                world.pos(victim),
                Some(aim),
                "landing under backwards={backwards}"
            );
            assert!(world.held(victim));
        }
    }
}

#[test]
fn migration_begins_with_its_full_controller_when_the_boss_modifier_store_is_full() {
    use crate::game::{Modifier, UnitOrder};
    use dotaoss_core::{ModifierKind, rules};
    use dotaoss_proto::{EffectId, Fixed, Vec2};
    let mut world = match_with_roshan();
    let boss = world.lairs[0].unit.expect("boss");
    for _ in 0..rules::MAX_MODIFIERS_PER_UNIT {
        let source = world.spawn();
        world.put_modifier(
            boss,
            Modifier::new(
                ModifierKind::BonusArmor {
                    armor: Fixed::ZERO,
                    effect: EffectId::FORTIFIED,
                },
                Some(source),
                None,
                None,
            ),
        );
    }
    assert_eq!(
        world.modifiers.get(boss).expect("full").len(),
        rules::MAX_MODIFIERS_PER_UNIT
    );
    world.clock_shift.game = dotaoss_proto::Ticks::new(
        world.schedule().horn + 15 * 60 * rules::TICKS_PER_SECOND - world.tick,
    );
    world.step();
    assert!(world.migrating(boss));
    assert_eq!(
        world
            .journey(boss)
            .map(|(_, stops, throws)| (stops, throws)),
        Some((0, 0))
    );
    world.note_journey_stop(boss, dotaoss_core::NeutralAbility::GrabAndThrow.id());
    world.settle();
    assert_eq!(
        world.stats.get(boss).expect("moving stats").move_speed,
        Fixed::from_int(340)
    );
    let at = world.pos(boss).expect("boss");
    world.set_order(
        boss,
        UnitOrder::Move {
            pos: at + Vec2::from_ints(100, 0),
        },
    );
    assert!(
        world
            .view_full()
            .units
            .iter()
            .find(|u| u.id == crate::game::wire_id(boss))
            .expect("shown boss")
            .effects
            .iter()
            .any(|e| e.id == EffectId(95))
    );
}

// “Base respawn timer now decreases by 1 minute every time Roshan is defeated”.
#[test]
fn roshan_minute_206_growth_saturates_without_fixed_overflow() {
    let mut world = World::new(&crate::KITS);
    world.tick = world.schedule().horn + 206 * 60 * dotaoss_core::rules::TICKS_PER_SECOND;
    let roshan = world.spawn_neutral(
        dotaoss_core::NeutralKind::Roshan,
        dotaoss_proto::Vec2::from_ints(7500, 7500),
        0,
        0,
    );
    world.refresh_stats();
    let max_hp = world.stats.get(roshan).expect("Roshan stats").max_hp;
    assert!(max_hp > dotaoss_proto::Fixed::from_int(32_000));
}
