//! End-to-end tests for Templar Assassin (`npc_dota_hero_templar_assassin`).

use bota_core::ModifierKind as Mk;
use bota_proto::{
    AbilityId as Ab, AbilitySlot, Cheat, DamageKind, EffectId as Ef, Fixed, HeroId, Order, SlotId,
    TalentSlot, Target, Team, Vec2,
};

use super::hero_harness::{HeroTestFixture, grant_scepter, grant_shard};
use crate::game::{Entity, Event, World, wire_id};

/// Steps `ticks` and returns every event they told.
fn step_events(f: &mut HeroTestFixture, ticks: u32) -> Vec<Event> {
    (0..ticks)
        .flat_map(|_| f.world.advance_trusted(&[]))
        .collect()
}

/// Every blow `source` dealt `target` among `events`, in the order they fell, by what dealt it.
fn blows_between(events: &[Event], source: Entity, target: Entity) -> Vec<i32> {
    events
        .iter()
        .filter_map(|event| match event.kind() {
            bota_proto::EventKind::Damaged {
                source: Some(from),
                target: hit,
                amount,
                ..
            } if from == wire_id(source) && hit == wire_id(target) => Some(amount),
            _ => None,
        })
        .collect()
}

fn set_ta_skills(f: &mut HeroTestFixture, hero_level: u8, q: u8, w: u8, e: u8, r: u8) {
    let skills: Vec<u8> = f
        .world
        .abilities
        .get(f.hero)
        .map(|book| {
            book.slots
                .iter()
                .map(|slot| match slot.id {
                    Ab::REFRACTION => q,
                    Ab::MELD => w,
                    Ab::PSI_BLADES => e,
                    Ab::PSIONIC_TRAP | Ab::PSIONIC_TRAP_SPRING => r,
                    _ => slot.level,
                })
                .collect()
        })
        .unwrap_or_default();
    f.set_level_and_skills(f.hero, hero_level, &skills);
}

fn slot_of(world: &World, unit: Entity, id: Ab) -> u8 {
    world
        .abilities
        .get(unit)
        .and_then(|b| b.slots.iter().position(|s| s.id == id))
        .expect("ability slot") as u8
}

fn learn_slot(world: &mut World, hero: Entity, slot: u8) {
    let book = world.abilities.get_mut(hero).expect("book");
    book.talents = book.talents.with(TalentSlot(slot));
    world.refresh_stats();
}

#[test]
fn templar_assassin_spawn_stats_and_inner_peace_innate() {
    let mut f = HeroTestFixture::new(HeroId::TEMPLAR_ASSASSIN, 1500);
    let s1 = f.world.stats.get(f.hero).copied().unwrap();
    assert_eq!(s1.attributes.strength, Fixed::from_int(21));
    assert_eq!(s1.attributes.agility, Fixed::from_int(23));
    assert_eq!(s1.attributes.intelligence, Fixed::from_int(20));
    assert_eq!(s1.move_speed, Fixed::from_int(315));
    assert_eq!(s1.attack_range, Fixed::from_int(250));
    assert_eq!(f.world.carried_level(f.hero, Ab::INNER_PEACE), 1);

    // Standing still past 0.2s (6 ticks) activates Inner Peace HP & Mana regen ramp (stats are per-tick).
    let base_hp_regen = s1.hp_regen;
    let base_mp_regen = s1.mana_regen;
    f.step(65);
    assert!(f.has_effect(f.hero, Ef::INNER_PEACE));
    let s_med = f.world.stats.get(f.hero).copied().unwrap();
    // Level 1 Inner Peace, fully ramped after 0.2 s and 1.85 s: 2.7 + 0.3 per level = 3.0
    // health and 2.2 + 0.2 = 2.4 mana a second (the real server reads 3.0 and 2.4 at level 1),
    // which the fixed point holds to within a step of a tick's worth.
    assert!(
        (s_med.hp_regen - base_hp_regen - Fixed::from_ratio(30, 300))
            .raw
            .abs()
            <= 1
    );
    assert!(
        (s_med.mana_regen - base_mp_regen - Fixed::from_ratio(24, 300))
            .raw
            .abs()
            <= 1
    );

    f.world
        .push_hit(Some(f.foe), f.hero, 100, DamageKind::Pure, None);
    f.step(1);
    assert!(
        !f.has_effect(f.hero, Ef::INNER_PEACE),
        "damage resets meditation"
    );
    f.step(65);
    assert!(f.has_effect(f.hero, Ef::INNER_PEACE));
    // Break disables Inner Peace meditation buff.
    f.world
        .apply_ability_mod(f.hero, Mk::Broken, Some(f.foe), Ab::MELD, Some(60));
    f.step(2);
    assert!(!f.has_effect(f.hero, Ef::INNER_PEACE));
}

#[test]
fn refraction_barrier_damage_instances_shard_and_talents() {
    let mut f = HeroTestFixture::new(HeroId::TEMPLAR_ASSASSIN, 220);
    set_ta_skills(&mut f, 7, 4, 0, 0, 0);
    let base_dmg = f.world.stats.get(f.hero).unwrap().damage;
    let q_slot = slot_of(&f.world, f.hero, Ab::REFRACTION);

    f.cast(0, q_slot, Target::None);
    f.step(2);
    assert!(f.has_effect(f.hero, Ef::REFRACTION_ABSORB));
    assert!(f.has_effect(f.hero, Ef::REFRACTION_DAMAGE));
    // L4 Refraction: +60 bonus damage, 6 * 30 = 180 barrier.
    assert_eq!(f.world.stats.get(f.hero).unwrap().damage, base_dmg + 60);

    // One oversized hit consumes exactly one barrier, with no damage spilling over.
    let hp_before = f.hp(f.hero);
    f.world.push_piercing_spell_hit(
        Some(f.foe),
        Ab::PSI_BLADES,
        f.hero,
        100,
        bota_proto::DamageKind::Pure,
        bota_core::rules::NOMINAL_BP,
    );
    f.step(1);
    assert_eq!(f.hp(f.hero), hp_before);
    assert!(f.has_effect(f.hero, Ef::REFRACTION_ABSORB));

    let barrier_count = |world: &World, unit| {
        world
            .modifiers
            .get(unit)
            .unwrap()
            .active()
            .filter(|held| held.kind.effect_id() == Ef::REFRACTION_ABSORB)
            .count()
    };
    assert_eq!(barrier_count(&f.world, f.hero), 5);
    let mut removal = crate::game::Hit::spell(
        Some(f.foe),
        None,
        f.hero,
        35,
        DamageKind::Pure,
        bota_core::rules::NOMINAL_BP,
    );
    removal.removal = true;
    f.world.hits.push_back(removal);
    let removed = step_events(&mut f, 1);
    assert_eq!(blows_between(&removed, f.foe, f.hero), vec![35]);
    assert_eq!(barrier_count(&f.world, f.hero), 5);

    // Attacking enemy consumes 1 Refraction damage instance (6 -> 5).
    f.order(
        0,
        Order::Attack {
            target: Target::Unit(wire_id(f.foe)),
        },
    );
    let swings = step_events(&mut f, 30);
    let attacks = swings
        .iter()
        .filter(|event| {
            matches!(
                event.kind(),
                bota_proto::EventKind::Damaged {
                    source: Some(from),
                    inflictor: None,
                    ..
                } if from == wire_id(f.hero)
            )
        })
        .count();
    let stacks_left = f
        .world
        .modifiers
        .get(f.hero)
        .and_then(|m| {
            m.active().find_map(|h| match h.kind {
                Mk::Stacks {
                    effect: Ef::REFRACTION_DAMAGE,
                    stacks,
                    ..
                } => Some(stacks),
                _ => None,
            })
        })
        .unwrap_or(0);
    assert_eq!(
        stacks_left as usize,
        6 - attacks,
        "every attack on the enemy consumes one of the six Refraction damage instances"
    );

    // Shard: +30 bonus damage and castable while stunned!
    grant_shard(&mut f.world, f.hero);
    f.world
        .abilities
        .get_mut(f.hero)
        .unwrap()
        .slots
        .iter_mut()
        .for_each(|s| s.cooldown = 0);
    // L20R (slot 5) dispels on cast, L25L (slot 6) adds +4 instances.
    learn_slot(&mut f.world, f.hero, 5);
    learn_slot(&mut f.world, f.hero, 6);
    f.world
        .apply_ability_mod(f.hero, Mk::Stunned, Some(f.foe), Ab::MELD, Some(90));
    f.world
        .apply_ability_mod(f.hero, Mk::Rooted, Some(f.foe), Ab::PSIONIC_TRAP, Some(90));
    f.world.ensure_stats(f.hero);
    assert!(f.world.held(f.hero));
    f.cast(0, q_slot, Target::None);
    f.step(2);
    assert!(f.world.held(f.hero), "basic dispel leaves the stun active");
    assert!(!f.world.rooted(f.hero), "basic dispel removes the root");
    assert_eq!(barrier_count(&f.world, f.hero), 10);
    assert_eq!(f.world.stats.get(f.hero).unwrap().damage, base_dmg + 90);
}

#[test]
fn meld_invis_armor_before_damage_true_strike_and_talents() {
    let mut f = HeroTestFixture::new(HeroId::TEMPLAR_ASSASSIN, 220);
    set_ta_skills(&mut f, 25, 0, 4, 0, 0);
    // Learn L15R (+225 meld attack range, slot 3), L20L (-4 meld armor, slot 4), L25R (0.8s bash, slot 7).
    learn_slot(&mut f.world, f.hero, 3);
    learn_slot(&mut f.world, f.hero, 4);
    learn_slot(&mut f.world, f.hero, 7);

    let w_slot = slot_of(&f.world, f.hero, Ab::MELD);
    let base_range = f.world.stats.get(f.hero).unwrap().attack_range;
    f.cast(0, w_slot, Target::None);
    f.step(2);
    assert!(f.has_effect(f.hero, Ef::MELD));
    assert!(f.world.stats.get(f.hero).unwrap().hides);
    assert_eq!(
        f.world.stats.get(f.hero).unwrap().attack_range,
        base_range + Fixed::from_int(225)
    );

    // Give foe 100% evasion to verify Meld cannot miss.
    f.world.apply_ability_mod(
        f.foe,
        Mk::StatMod {
            effect: Ef::BLUR_ACTIVE,
            stackable: false,
            delta: bota_core::StatDelta {
                evasion_pct: 100,
                ..bota_core::StatDelta::ZERO
            },
            flags: bota_core::ModFlags::NONE,
        },
        Some(f.foe),
        Ab::MELD,
        Some(300),
    );
    f.world.ensure_stats(f.foe);
    let foe_armor_before = f.world.stats.get(f.foe).unwrap().armor;
    let foe_hp_before = f.hp(f.foe);

    f.order(
        0,
        Order::Attack {
            target: Target::Unit(wire_id(f.foe)),
        },
    );
    let events = step_events(&mut f, 20);
    assert!(!f.has_effect(f.hero, Ef::MELD), "attacking must break Meld");
    assert!(
        f.has_effect(f.foe, Ef::MELD_ARMOR),
        "Meld must apply armor debuff"
    );
    let foe_armor_after = f.world.stats.get(f.foe).unwrap().armor;
    // L4 (-8) + L20L (-4) = -12 armor.
    assert_eq!(foe_armor_before - foe_armor_after, Fixed::from_int(12));
    // The rank-four 200 Physical packet hits after the cut: 13/6 − 12 armor
    // multiplies damage by 2 − 100/159.
    assert_eq!(
        super::hero_harness::damage_from(
            &events,
            f.hero,
            f.foe,
            Some(bota_proto::Inflictor::Ability(Ab::MELD)),
        ),
        Some(275)
    );
    assert!(
        f.hp(f.foe) < foe_hp_before - Fixed::from_int(200),
        "Meld strike must hit through 100% evasion and deal bonus Physical damage"
    );
    assert!(
        f.has_effect(f.foe, Ef::STUNNED),
        "L25R Meld must bash target"
    );
}

#[test]
fn psi_blades_range_pure_spill_break_and_illusion_safety() {
    let mut f = HeroTestFixture::new(HeroId::TEMPLAR_ASSASSIN, 250);
    set_ta_skills(&mut f, 7, 0, 0, 4, 0);
    // L4 Psi Blades: +200 attack range (250 + 200 = 450).
    assert_eq!(
        f.world.stats.get(f.hero).unwrap().attack_range,
        Fixed::from_int(450)
    );

    // Place a second enemy directly behind f.foe along the attack line (offset from mid = (450, 0)), with BKB active!
    let behind = f.spawn_seated(2, Team::Dire, HeroId::SVEN, (450, 0));
    f.world
        .apply_ability_mod(behind, Mk::SpellImmunity, Some(behind), Ab::MELD, Some(300));
    f.world.ensure_stats(behind);
    let behind_hp_before = f.hp(behind);

    f.order(
        0,
        Order::Attack {
            target: Target::Unit(wire_id(f.foe)),
        },
    );
    f.step(25);
    assert!(
        f.hp(behind) < behind_hp_before,
        "Psi Blades must spill 100% Pure damage through BKB behind primary target"
    );

    f.order(
        0,
        Order::Move {
            target: Target::None,
        },
    );
    let illusion = f
        .world
        .spawn_illusion(crate::game::IllusionSpec {
            owner: f.hero,
            template_unit: f.hero,
            pos: f.pos(f.hero),
            facing: bota_proto::Angle::default(),
            dealt_bp: bota_core::rules::NOMINAL_BP,
            taken_bp: bota_core::rules::NOMINAL_BP,
            item_potency: bota_core::ItemPotency::ILLUSION,
            inflictor: None,
            lifetime: crate::game::IllusionLifetime::TimedLife(90),
            bounty_override: None,
            copy_hp_mana: true,
        })
        .expect("Psi Blades illusion");
    assert_eq!(f.world.carried_level(illusion, Ab::PSI_BLADES), 4);
    let primary_hp = f.hp(f.foe);
    f.world
        .perform_instant_attack(crate::game::InstantAttackSpec::with_procs(illusion, f.foe));
    let landed = step_events(&mut f, 1);
    assert!(f.hp(f.foe) < primary_hp, "the illusion attack landed");
    assert!(
        blows_between(&landed, illusion, behind).is_empty()
            && blows_between(&landed, f.hero, behind).is_empty(),
        "illusion attacks never spill"
    );

    // Break disables Psi Blades bonus attack range.
    f.world
        .apply_ability_mod(f.hero, Mk::Broken, Some(f.foe), Ab::MELD, Some(60));
    f.world.ensure_stats(f.hero);
    assert_eq!(
        f.world.stats.get(f.hero).unwrap().attack_range,
        Fixed::from_int(250)
    );
}

#[test]
fn psionic_trap_spring_charge_cap_scepter_projection_and_reset() {
    let mut f = HeroTestFixture::new(HeroId::TEMPLAR_ASSASSIN, 300);
    set_ta_skills(&mut f, 18, 0, 1, 0, 3);
    f.set_level_and_skills(f.foe, 18, []);
    f.world.set_order(f.hero, crate::game::UnitOrder::Stand);
    f.world.set_order(f.foe, crate::game::UnitOrder::Stand);
    grant_scepter(&mut f.world, f.hero);
    f.world.sync_shard_abilities();
    let r_slot = slot_of(&f.world, f.hero, Ab::PSIONIC_TRAP);
    let d_slot = slot_of(&f.world, f.hero, Ab::PSIONIC_TRAP_SPRING);
    let f_slot = slot_of(&f.world, f.hero, Ab::PSIONIC_PROJECTION);
    let foe_pos = f.pos(f.foe);

    // Cast Psionic Trap on foe.
    f.cast(0, r_slot, Target::Pos(foe_pos));
    f.step(12);
    assert_eq!(f.world.templar_assassin.traps.len(), 1);
    assert!(!f.world.templar_assassin.traps[0].faded);

    // Advance 70 ticks (> 2s fade time, partially charged).
    f.step(70);
    assert!(f.world.templar_assassin.traps[0].faded);

    // Spring trap via linked sub-ability `Trap` (D).
    f.cast(0, d_slot, Target::None);
    let events: Vec<_> = (0..35).flat_map(|_| f.world.advance_trusted(&[])).collect();
    assert!(f.world.templar_assassin.traps.is_empty());
    assert!(f.has_effect(f.foe, Ef::PSIONIC_TRAP_SLOW));
    assert!(
        f.has_effect(f.foe, Ef::SILENCED),
        "Scepter trap spring must silence"
    );
    assert!(
        !events.iter().any(|event| matches!(
            event.kind(),
            bota_proto::EventKind::Damaged {
                inflictor: Some(bota_proto::Inflictor::Ability(Ab::PSIONIC_TRAP)),
                ..
            }
        )),
        "an undercharged trap only slows and silences"
    );

    assert!(f.world.cast_psionic_trap(f.hero, 2, Target::Pos(foe_pos)));
    f.step(105);
    assert_eq!(f.world.templar_assassin.traps[0].age_ticks, 105);
    f.cast(0, d_slot, Target::None);
    let events: Vec<_> = (0..35).flat_map(|_| f.world.advance_trusted(&[])).collect();
    assert!(
        events.iter().any(|event| matches!(
            event.kind(),
            bota_proto::EventKind::Damaged {
                inflictor: Some(bota_proto::Inflictor::Ability(Ab::PSIONIC_TRAP)),
                kind: DamageKind::Magical,
                ..
            }
        )),
        "a charged trap deals Magical DoT"
    );

    // Place another trap far away and cast Scepter Psionic Projection (F) to teleport & spring it.
    let far = Vec2 {
        x: foe_pos.x + Fixed::from_int(600),
        y: foe_pos.y,
    };
    f.world
        .abilities
        .get_mut(f.hero)
        .unwrap()
        .slots
        .iter_mut()
        .for_each(|s| s.cooldown = 0);
    f.cast(0, r_slot, Target::Pos(far));
    f.step(15);
    assert_eq!(f.world.templar_assassin.traps.len(), 1);

    let projection_victim = f.spawn_seated(2, Team::Dire, HeroId::SVEN, (1150, 0));
    f.world.transform.get_mut(projection_victim).unwrap().pos = far + Vec2::from_ints(250, 0);
    f.world
        .set_order(projection_victim, crate::game::UnitOrder::Stand);
    let projection_hp = f.hp(projection_victim);
    f.cast(0, slot_of(&f.world, f.hero, Ab::MELD), Target::None);
    f.step(1);
    assert!(f.has_effect(f.hero, Ef::MELD));
    f.cast(0, f_slot, Target::Pos(far));
    for _ in 0..25 {
        if f.world.is_channelling(f.hero) {
            break;
        }
        f.step(1);
    }
    assert!(f.world.is_channelling(f.hero));
    assert!(f.has_effect(f.hero, Ef::MELD));
    assert!(f.world.templar_assassin.traps[0].age_ticks + 60 < 105);
    f.step(60);
    assert!(f.hp(projection_victim) < projection_hp);
    assert!(f.has_effect(projection_victim, Ef::SILENCED));
    assert!(
        f.world
            .modifiers
            .get(projection_victim)
            .unwrap()
            .active()
            .any(|held| {
                matches!(
                    held.kind,
                    Mk::Periodic {
                        effect: Ef::PSIONIC_TRAP_SLOW,
                        amount: 40,
                        ..
                    }
                )
            })
    );
    assert!(
        f.pos(f.hero).within(far, Fixed::from_int(120)),
        "Psionic Projection must teleport TA to target trap"
    );
    assert!(
        f.world.templar_assassin.traps.is_empty(),
        "Psionic Projection must spring the destination trap"
    );

    // Place a trap and verify ResetHero cleans up all TA state.
    f.world
        .abilities
        .get_mut(f.hero)
        .unwrap()
        .slots
        .iter_mut()
        .for_each(|s| s.cooldown = 0);
    f.cast(0, r_slot, Target::Pos(f.pos(f.hero)));
    f.step(15);
    assert_eq!(f.world.templar_assassin.traps.len(), 1);
    let first = f.world.templar_assassin.traps[0].unit;
    for _ in 0..11 {
        assert!(
            f.world
                .cast_psionic_trap(f.hero, 2, Target::Pos(f.pos(f.hero)))
        );
    }
    assert_eq!(f.world.templar_assassin.traps.len(), 11);
    assert!(
        !f.world.entities.contains(first),
        "the oldest trap was evicted"
    );
    f.world.cheats = true;
    f.world
        .cheat(SlotId(0), Some(f.hero), Cheat::ResetHero, &mut Vec::new());
    assert!(f.world.templar_assassin.traps.is_empty());
    assert!(f.world.templar_assassin.meld_anchors.is_empty());
    assert!(f.world.templar_assassin.projections.is_empty());
}

#[test]
fn psionic_trap_learn_order_spends_one_point_for_parent_and_link() {
    let mut f = HeroTestFixture::new(HeroId::TEMPLAR_ASSASSIN, 400);
    set_ta_skills(&mut f, 6, 3, 2, 0, 0);
    let trap = super::hero_harness::button_of_book_slot(
        &f.world,
        0,
        slot_of(&f.world, f.hero, Ab::PSIONIC_TRAP),
    );
    f.order(0, Order::Learn { slot: trap });
    assert_eq!(f.world.carried_level(f.hero, Ab::PSIONIC_TRAP), 1);
    assert_eq!(f.world.carried_level(f.hero, Ab::PSIONIC_TRAP_SPRING), 1);
    assert_eq!(f.world.abilities.get(f.hero).unwrap().points_spent(), 6);
    let psi_blades = super::hero_harness::button_of_book_slot(
        &f.world,
        0,
        slot_of(&f.world, f.hero, Ab::PSI_BLADES),
    );
    f.order(0, Order::Learn { slot: psi_blades });
    assert_eq!(f.world.carried_level(f.hero, Ab::PSI_BLADES), 0);
}

#[test]
fn trap_cursor_cast_and_self_detonation_target_the_selected_traps() {
    let mut f = HeroTestFixture::new(HeroId::TEMPLAR_ASSASSIN, 300);
    set_ta_skills(&mut f, 6, 0, 0, 0, 1);
    let far = f.mid + Vec2::from_ints(500, 0);
    assert!(f.world.cast_psionic_trap(f.hero, 0, Target::Pos(f.mid)));
    assert!(f.world.cast_psionic_trap(f.hero, 0, Target::Pos(far)));
    let near_trap = f.world.templar_assassin.traps[0].unit;
    let far_trap = f.world.templar_assassin.traps[1].unit;
    let spring = slot_of(&f.world, f.hero, Ab::PSIONIC_TRAP_SPRING);
    f.order(
        0,
        Order::ToggleAuto {
            slot: AbilitySlot(spring),
        },
    );
    f.cast(0, spring, Target::Pos(far));
    assert!(!f.world.entities.contains(far_trap));
    assert!(f.world.entities.contains(near_trap));
    let command = crate::game::Command {
        slot: SlotId(0),
        unit: Some(wire_id(near_trap)),
        order: Order::Cast {
            slot: AbilitySlot(0),
            target: Target::None,
        },
        queue: false,
        seq: 1,
    };
    f.world.advance_checked(&[command]);
    assert!(f.world.refused.is_empty());
    assert!(!f.world.entities.contains(near_trap));
    assert!(f.world.templar_assassin.traps.is_empty());
}

#[test]
fn psionic_trap_does_not_block_camps_and_has_fragile_pips() {
    let map = bota_core::map_of(bota_proto::MapId(0));
    let camp = &map.camps[0];
    let at = camp.pos;
    let caster_at = camp.spawn_box.min - Vec2::from_ints(160, 0);
    let mut world = World::on_map(map);
    let caster = world.spawn_hero(
        Team::Radiant,
        caster_at,
        SlotId(0),
        HeroId::TEMPLAR_ASSASSIN,
    );
    world.ensure_stats(caster);
    world.fill_pools(caster);
    assert!(world.cast_psionic_trap(caster, 0, Target::Pos(at)));
    let trap = world.templar_assassin.traps[0].unit;
    assert_eq!(world.stats.get(trap).unwrap().vision, Fixed::from_int(250));
    assert!(
        !world
            .modifiers
            .get(trap)
            .unwrap()
            .active()
            .any(|held| matches!(held.kind, Mk::TimedLife))
    );
    world.fill_camps_now();
    assert!(world.entities.iter().any(|unit| {
        world
            .camp_home
            .get(unit)
            .is_some_and(|home| home.camp == Some(0))
    }));

    let melee = world.spawn_hero(Team::Dire, caster_at, SlotId(1), HeroId::SVEN);
    world.ensure_stats(melee);
    world.fill_pools(melee);
    world.perform_instant_attack(crate::game::InstantAttackSpec::with_procs(melee, trap));
    world.step();
    assert!(!world.alive(trap));
    assert!(world.templar_assassin.traps.is_empty());
}

#[test]
fn psi_blades_spill_hits_every_victim_alike_and_carries_meld_without_bash() {
    let mut f = HeroTestFixture::new(HeroId::TEMPLAR_ASSASSIN, 230);
    set_ta_skills(&mut f, 25, 0, 1, 1, 0);
    learn_slot(&mut f.world, f.hero, 7);
    let far = f.spawn_seated(2, Team::Dire, HeroId::SVEN, (500, 0));
    let near = f.spawn_seated(3, Team::Dire, HeroId::SVEN, (370, 0));
    let (far_hp, near_hp) = (f.hp(far), f.hp(near));
    let damage_without_meld = f.world.stats.get(f.hero).unwrap().damage;
    f.cast(0, slot_of(&f.world, f.hero, Ab::MELD), Target::None);
    f.order(
        0,
        Order::Attack {
            target: Target::Unit(wire_id(f.foe)),
        },
    );
    f.step(22);
    let near_loss = (near_hp - f.hp(near)).to_int();
    let far_loss = (far_hp - f.hp(far)).to_int();
    assert!(
        near_loss > damage_without_meld * 70 / 100 + 15,
        "near spill includes Meld's bonus damage"
    );
    // Build 6997: both witnesses on the spill line lose the same amount.
    assert_eq!(
        far_loss, near_loss,
        "the spill does not compound per victim"
    );
    assert!(f.has_effect(f.foe, Ef::STUNNED));
    for victim in [near, far] {
        assert!(f.has_effect(victim, Ef::MELD_ARMOR));
        assert!(!f.has_effect(victim, Ef::STUNNED));
    }
}

#[test]
fn ramped_inner_peace_does_not_rederive_a_meditating_templar_each_tick() {
    let mut f = HeroTestFixture::new(HeroId::TEMPLAR_ASSASSIN, 2000);
    f.step(80);
    assert!(f.has_effect(f.hero, Ef::INNER_PEACE));
    let ramped = f.world.stats.get(f.hero).copied().unwrap().hp_regen;
    f.step(1);
    assert!(
        !f.world.stats_were_flushed(f.hero),
        "a fully ramped Inner Peace changes no stat input"
    );
    assert_eq!(f.world.stats.get(f.hero).unwrap().hp_regen, ramped);
}
