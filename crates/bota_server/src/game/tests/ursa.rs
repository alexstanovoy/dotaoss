//! Ursa (`npc_dota_hero_ursa`) Dota 7.42 end-to-end tests.

use bota_core::{ModFlags, ModifierKind, StatDelta, rules};
use bota_proto::{
    AbilityId, Cheat, EffectId, Fixed, HeroId, ItemId, Order, SlotId, TalentSlot, Target, Team,
    Vec2,
};

use super::hero_harness::{
    HeroTestFixture, give_item, grant_scepter, grant_shard, push_attack_hit, spawn_creep, stats_of,
};
use crate::game::{Entity, Event, InstantAttackSpec, Modifier, World, wire_id};
use bota_proto::{EventKind, Inflictor};

/// Steps `ticks` ticks and returns every event they told.
fn run(f: &mut HeroTestFixture, ticks: u32) -> Vec<Event> {
    (0..ticks)
        .flat_map(|_| f.world.advance_trusted(&[]))
        .collect()
}

/// Every health loss `target` suffered in `events`, as `(inflictor, amount)`.
fn losses_of(events: &[Event], target: Entity) -> Vec<(Option<Inflictor>, i32)> {
    events
        .iter()
        .filter_map(|event| match event.kind() {
            EventKind::Damaged {
                target: on,
                amount,
                inflictor,
                ..
            } if on == wire_id(target) => Some((inflictor, amount)),
            _ => None,
        })
        .collect()
}

/// Float rounding of a Q16.16 result is the only slack: 1e-3.
#[track_caller]
fn assert_fixed(actual: Fixed, expected: Fixed, what: &str) {
    assert!(
        (actual - expected).abs() <= Fixed::from_ratio(1, 1000),
        "{what}: {actual:?} != {expected:?}"
    );
}

fn ursa_arena(enemy_offset: i32) -> HeroTestFixture {
    HeroTestFixture::new(HeroId::URSA, enemy_offset)
}

fn set_ursa_skills(f: &mut HeroTestFixture, hero_level: u8, q: u8, w: u8, e: u8, r: u8) {
    let skills: Vec<u8> = f
        .world
        .abilities
        .get(f.hero)
        .map(|book| {
            book.slots
                .iter()
                .map(|slot| match slot.id {
                    AbilityId::EARTHSHOCK => q,
                    AbilityId::OVERPOWER => w,
                    AbilityId::FURY_SWIPES => e,
                    AbilityId::URSA_ENRAGE => r,
                    _ => slot.level,
                })
                .collect()
        })
        .unwrap_or_default();
    f.set_level_and_skills(f.hero, hero_level, &skills);
}

fn grant_talent(world: &mut World, hero: Entity, slot: u8) {
    let book = world.abilities.get_mut(hero).expect("book");
    book.talents = book.talents.with(TalentSlot(slot));
    world.refresh_stats();
}

#[test]
fn earthshock_hop_root_disable_stun_interrupt_bkb_shard_l25_charges_and_refresh() {
    let mut f = ursa_arena(350);
    set_ursa_skills(&mut f, 25, 4, 0, 4, 0);
    f.world.put_modifier(
        f.hero,
        Modifier::new(ModifierKind::Disarmed, None, None, Some(600)),
    );
    f.world.refresh_stats();

    // Dota 7.23f-7.42a: Rooted Ursa can still cast Earthshock in place (no hop displacement).
    f.world.put_modifier(
        f.hero,
        Modifier::new(ModifierKind::Rooted, Some(f.foe), None, Some(60)),
    );
    f.world.refresh_stats();
    let es_order = Order::Cast {
        slot: bota_proto::AbilitySlot(0),
        target: Target::None,
    };
    assert!(
        f.world.validate_order(SlotId(0), None, &es_order).is_ok(),
        "Rooted Ursa must be allowed to cast Earthshock in place"
    );
    let rooted_pos = f.world.pos(f.hero).unwrap();
    f.cast(0, 0, Target::None);
    let _ = run(&mut f, 12);
    assert_eq!(
        f.world.pos(f.hero).unwrap(),
        rooted_pos,
        "Rooted Earthshock must slam in place without hopping forward"
    );
    f.step(65);
    // Reset cooldown & health before testing normal unrooted Earthshock hop below.
    if let Some(book) = f.world.abilities.get_mut(f.hero)
        && let Some(slot) = book.slots.get_mut(0)
    {
        slot.cooldown = 0;
    }
    f.world.fill_pools(f.foe);
    f.world
        .remove_modifiers_where(f.foe, crate::game::RemovalReason::Teardown, |h| {
            h.kind.effect_id() == EffectId::EARTHSHOCK_SLOW
        });
    f.world.refresh_stats();

    // Normal Earthshock: hops 250u forward over 0.25s and slams for 260 Magical damage + -40% slow.
    let start_pos = f.world.pos(f.hero).unwrap();
    f.cast(0, 0, Target::None);
    let events = run(&mut f, 12);
    let end_pos = f.world.pos(f.hero).unwrap();
    let hopped =
        (end_pos.x - start_pos.x).to_int().abs() + (end_pos.y - start_pos.y).to_int().abs();
    assert!(
        (200..=260).contains(&hopped),
        "expected ~250u Earthshock forward hop, moved {hopped}u"
    );
    // 260 at L4 through Pudge's 27 % magic resistance: 189.8, reported 190.
    assert_eq!(
        losses_of(&events, f.foe),
        [(Some(Inflictor::Ability(AbilityId::EARTHSHOCK)), 190)],
        "Earthshock slam"
    );
    // movement_slow -40% of Pudge's 280.
    assert_fixed(
        stats_of(&f.world, f.foe).move_speed,
        Fixed::from_int(168),
        "Earthshock slow",
    );

    // 7.42 BKB AoE magical damage + Shard (+3 Fury Swipes stacks) + L25R (2 charges).
    grant_shard(&mut f.world, f.hero);
    grant_talent(&mut f.world, f.hero, 7); // L25R: 2 Earthshock charges, 0.25s CD
    f.world.abilities.get_mut(f.hero).unwrap().slots[0].cooldown = 0;
    f.world.mana.get_mut(f.hero).unwrap().mana = stats_of(&f.world, f.hero).max_mana;
    f.world.put_modifier(
        f.foe,
        Modifier::new(ModifierKind::SpellImmunity, Some(f.foe), None, Some(300)),
    );
    f.world
        .remove_modifiers_where(f.foe, crate::game::RemovalReason::Replaced, |h| {
            h.kind.effect_id() == EffectId::EARTHSHOCK_SLOW
        });
    f.world.refresh_stats();

    let ms_bkb = stats_of(&f.world, f.foe).move_speed;
    f.cast(0, 0, Target::None);
    let events = run(&mut f, 12);
    // 260 through 27 % and BKB's 60 % (29.2 % lands): 75.92, reported 76.
    assert_eq!(
        losses_of(&events, f.foe),
        [(Some(Inflictor::Ability(AbilityId::EARTHSHOCK)), 76)],
        "7.42 Earthshock magical damage must hit BKB'd enemy"
    );
    assert_eq!(
        stats_of(&f.world, f.foe).move_speed,
        ms_bkb,
        "Earthshock slow must be suppressed on Debuff-Immune enemy"
    );
    let swipe_stacks = f.world.modifiers.get(f.foe).and_then(|m| {
        m.active().find_map(|h| match h.kind {
            ModifierKind::Stacks {
                effect: EffectId::FURY_SWIPES,
                stacks,
                ..
            } => Some(stacks),
            _ => None,
        })
    });
    assert_eq!(
        swipe_stacks,
        Some(3),
        "Shard Earthshock must apply 3 Fury Swipes stacks (piercing BKB)"
    );

    // Spend 2nd charge, then verify P1 #9: `refresh_cooldowns` restores Earthshock charges to 2!
    f.cast(0, 0, Target::None);
    f.step(12);
    assert_eq!(
        f.world.remaining_charges(f.hero, AbilityId::EARTHSHOCK),
        Some(0)
    );
    f.world.refresh_cooldowns(f.hero, false);
    assert_eq!(
        f.world.remaining_charges(f.hero, AbilityId::EARTHSHOCK),
        Some(2),
        "refresh_cooldowns must restore L25R Earthshock charges to max"
    );

    // P2 #12: Stun mid-hop interrupts EarthshockHop without slamming.
    f.cast(0, 0, Target::None);
    let mut events = run(&mut f, 2);
    f.world.put_modifier(
        f.hero,
        Modifier::new(ModifierKind::Stunned, Some(f.foe), None, Some(30)),
    );
    f.world.refresh_stats();
    events.extend(run(&mut f, 12));
    assert!(
        !f.world.modifiers.get(f.hero).is_some_and(|m| {
            m.active()
                .any(|h| matches!(h.kind, ModifierKind::EarthshockHop { .. }))
        }),
        "Stun must interrupt EarthshockHop"
    );
    assert_eq!(
        losses_of(&events, f.foe),
        [],
        "Interrupted EarthshockHop must not deal landing slam damage"
    );
}

#[test]
fn overpower_attack_speed_slow_resist_missed_charge_consumption_and_l25_talent() {
    let mut f = ursa_arena(100);
    set_ursa_skills(&mut f, 25, 0, 4, 0, 0); // L4 Overpower: 6 attacks, +400 AS, 25% slow resist

    let as_before = stats_of(&f.world, f.hero).attack_speed.to_int();
    let sr_before = stats_of(&f.world, f.hero).slow_resist_bp;
    f.cast(0, 1, Target::None);
    f.step(12); // past 0.3s cast point
    assert_eq!(
        stats_of(&f.world, f.hero).attack_speed.to_int(),
        as_before + 400,
        "Overpower must grant +400 attack speed"
    );
    assert_eq!(
        stats_of(&f.world, f.hero).slow_resist_bp,
        sr_before + 2500,
        "Overpower must grant 25% slow resistance"
    );

    // P1 #8: Missed attacks (100% blind) MUST still consume Overpower charges!
    let get_overpower_stacks = |w: &World, u: Entity| {
        w.modifiers.get(u).and_then(|m| {
            m.active().find_map(|h| match h.kind {
                ModifierKind::Stacks {
                    effect: EffectId::OVERPOWER,
                    stacks,
                    ..
                } => Some(stacks),
                _ => None,
            })
        })
    };
    let before_miss = get_overpower_stacks(&f.world, f.hero).expect("overpower active");
    f.world.put_modifier(
        f.hero,
        Modifier::new(
            ModifierKind::StatMod {
                effect: EffectId::SLOWED,
                stackable: false,
                delta: StatDelta {
                    evasion_pct: -100,
                    ..StatDelta::ZERO
                },
                flags: ModFlags::NONE,
            },
            Some(f.foe),
            None,
            Some(60),
        ),
    );
    f.world.refresh_stats();
    f.world.perform_instant_attack(InstantAttackSpec {
        can_miss: true,
        ..InstantAttackSpec::with_procs(f.hero, f.foe)
    });
    f.step(1);
    let after_miss = get_overpower_stacks(&f.world, f.hero).unwrap_or(0);
    assert_eq!(
        after_miss,
        before_miss - 1,
        "Missed attack must decrement Overpower charges by one"
    );

    // Clear blind and consume remaining charges via landed hits.
    f.world
        .remove_modifiers_where(f.hero, crate::game::RemovalReason::Replaced, |h| {
            h.kind.effect_id() == EffectId::SLOWED
        });
    f.world.refresh_stats();
    for _ in 0..after_miss {
        push_attack_hit(&mut f.world, f.hero, f.foe, 30);
        f.step(1);
    }
    assert!(
        !f.world.modifiers.get(f.hero).is_some_and(|m| {
            m.active()
                .any(|h| h.kind.effect_id() == EffectId::OVERPOWER)
        }),
        "Overpower must expire once all 6 strikes are consumed"
    );

    // L25L (+3 Overpower attacks -> 9 charges).
    grant_talent(&mut f.world, f.hero, 6);
    f.world.abilities.get_mut(f.hero).unwrap().slots[1].cooldown = 0;
    f.world.mana.get_mut(f.hero).unwrap().mana = stats_of(&f.world, f.hero).max_mana;
    f.cast(0, 1, Target::None);
    f.step(12);
    let stacks = f.world.modifiers.get(f.hero).and_then(|m| {
        m.active().find_map(|h| match h.kind {
            ModifierKind::Stacks {
                effect: EffectId::OVERPOWER,
                stacks,
                ..
            } => Some(stacks),
            _ => None,
        })
    });
    assert_eq!(stacks, Some(9), "L25L must grant 9 Overpower strikes");
}

#[test]
fn fury_swipes_rides_on_attack_keeps_damage_under_break_and_maul_current_hp_innate() {
    let mut f = ursa_arena(100);
    set_ursa_skills(&mut f, 20, 0, 0, 4, 0); // L4 Fury Swipes: 36 dmg/stack

    // Maul innate: bonus attack damage scales with current HP (1.75%, +0.5% with L15R).
    f.world.refresh_stats();
    let full_hp = f.hp(f.hero);
    let dmg_full = stats_of(&f.world, f.hero).damage;
    let half_hp = Fixed::from_int(full_hp.to_int() / 2);
    f.world.health.get_mut(f.hero).unwrap().hp = half_hp;
    f.world.refresh_stats();
    let dmg_half = stats_of(&f.world, f.hero).damage;
    // 1.75% of the 800 HP lost: 14.
    assert_eq!(full_hp, Fixed::from_int(1600));
    assert_eq!(dmg_full - dmg_half, 14);
    grant_talent(&mut f.world, f.hero, 3);
    f.world.health.get_mut(f.hero).unwrap().hp = full_hp;
    f.world.refresh_stats();
    let dmg_l15 = stats_of(&f.world, f.hero).damage;
    // +0.5% of the 1600 HP: 8.
    assert_eq!(dmg_l15 - dmg_full, 8);

    // P0 #2: Fury Swipes rides directly on the attack's strike damage (lifesteal sees it!),
    // escalates per hit, and under Break does NOT add new stacks yet STILL deals existing-stack damage!
    give_item(&mut f.world, f.hero, SlotId(0), ItemId::MORBID_MASK);
    f.world.put_modifier(
        f.hero,
        Modifier::new(ModifierKind::Disarmed, None, None, Some(600)),
    );
    f.world.refresh_stats();
    let ursa_pos = f.world.pos(f.hero).unwrap();
    let creep = spawn_creep(
        &mut f.world,
        Team::Dire,
        ursa_pos
            + Vec2 {
                x: rules::units(120),
                y: rules::units(0),
            },
    );
    let hp0 = f.hp(creep).to_int();
    f.world.perform_instant_attack(InstantAttackSpec {
        can_miss: false,
        ..InstantAttackSpec::with_procs(f.hero, creep)
    });
    f.step(1);
    let drop1 = hp0 - f.hp(creep).to_int();
    let hp1 = f.hp(creep).to_int();
    f.world.perform_instant_attack(InstantAttackSpec {
        can_miss: false,
        ..InstantAttackSpec::with_procs(f.hero, creep)
    });
    f.step(1);
    let drop2 = hp1 - f.hp(creep).to_int();
    assert!(
        drop2 > drop1 + 20,
        "2nd Fury Swipes attack must deal strictly more damage than 1st ({drop1} vs {drop2})"
    );

    // Under Break: no new stack is added (stays at 2), BUT existing 2 stacks (+72) STILL apply!
    f.world.put_modifier(
        f.hero,
        Modifier::new(ModifierKind::Broken, Some(f.foe), None, Some(200)),
    );
    f.world.refresh_stats();
    let max_creep_hp = stats_of(&f.world, creep).max_hp;
    f.world.health.get_mut(creep).unwrap().hp = max_creep_hp;
    let hp2 = f.hp(creep).to_int();
    f.world.perform_instant_attack(InstantAttackSpec {
        can_miss: false,
        ..InstantAttackSpec::with_procs(f.hero, creep)
    });
    f.step(1);
    let drop_broken_with_stacks = hp2 - f.hp(creep).to_int();
    let stacks_after_break = f.world.modifiers.get(creep).and_then(|m| {
        m.active().find_map(|h| match h.kind {
            ModifierKind::Stacks {
                effect: EffectId::FURY_SWIPES,
                stacks,
                ..
            } => Some(stacks),
            _ => None,
        })
    });
    assert_eq!(
        stacks_after_break,
        Some(2),
        "Break must stop Fury Swipes from adding new stacks"
    );
    // Compare against a fresh creep with 0 stacks while Broken.
    let creep2 = spawn_creep(
        &mut f.world,
        Team::Dire,
        ursa_pos
            + Vec2 {
                x: rules::units(120),
                y: rules::units(20),
            },
    );
    let hp_fresh = f.hp(creep2).to_int();
    f.world.perform_instant_attack(InstantAttackSpec {
        can_miss: false,
        ..InstantAttackSpec::with_procs(f.hero, creep2)
    });
    f.step(1);
    let drop_broken_zero_stacks = hp_fresh - f.hp(creep2).to_int();
    assert!(
        drop_broken_with_stacks > drop_broken_zero_stacks + 40,
        "Broken Ursa must still deal bonus damage from existing Fury Swipes stacks ({drop_broken_with_stacks} vs {drop_broken_zero_stacks})"
    );
}

#[test]
fn enrage_damage_reduction_status_resist_strong_dispel_and_scepter_while_stunned() {
    let mut f = ursa_arena(200);
    set_ursa_skills(&mut f, 18, 0, 0, 0, 3); // L3 Enrage: 30s CD (18s Scepter), 80% DR, 50% SR

    // Without Scepter, Enrage cannot be cast while stunned.
    f.world.put_modifier(
        f.hero,
        Modifier::new(ModifierKind::Stunned, Some(f.foe), None, Some(150)),
    );
    f.world.refresh_stats();
    let enrage_order = Order::Cast {
        slot: bota_proto::AbilitySlot(4),
        target: Target::None,
    };
    assert!(
        f.world
            .validate_order(SlotId(0), None, &enrage_order)
            .is_err(),
        "Enrage without Scepter must not be castable while stunned"
    );

    // With Scepter, Enrage IS castable while stunned, Strong-Dispels the stun, and uses 18s CD.
    grant_scepter(&mut f.world, f.hero);
    grant_talent(&mut f.world, f.hero, 2); // L15L: +25% Enrage status resistance -> 75%
    let res_scepter = f.world.validate_order(SlotId(0), None, &enrage_order);
    assert!(
        res_scepter.is_ok(),
        "Scepter Enrage must be castable while stunned, got {res_scepter:?}"
    );
    f.order(0, enrage_order);
    f.step(2);
    assert!(
        !f.world.held(f.hero),
        "Enrage Strong Dispel must clear stun"
    );
    assert_eq!(
        stats_of(&f.world, f.hero).status_resist_bp,
        7500,
        "L15L Enrage must grant 75% status resistance"
    );
    let cd_ticks = f.world.abilities.get(f.hero).unwrap().slots[4].cooldown;
    // 18s with the Scepter, 2 ticks into it.
    assert_eq!(cd_ticks, 540 - 2, "Scepter L3 Enrage cooldown");

    // 80% incoming damage reduction while Enraged.
    f.world
        .push_hit(Some(f.foe), f.hero, 200, bota_proto::DamageKind::Pure, None);
    let events = run(&mut f, 1);
    assert_eq!(
        losses_of(&events, f.hero),
        [(None, 40)],
        "Enrage 80% damage reduction must cut 200 Pure damage to 40"
    );
}

#[test]
fn ursa_abilities_work_on_non_ursa_body_reset_hero_and_deterministic() {
    let run = || {
        let mut f = HeroTestFixture::new(HeroId::SVEN, 150);
        let book = f.world.abilities.get_mut(f.hero).unwrap();
        book.slots[0].id = AbilityId::MAUL;
        book.slots[0].level = 1;
        book.slots[1].id = AbilityId::OVERPOWER;
        book.slots[1].level = 4;
        f.world.refresh_stats();

        let base_sven = HeroTestFixture::new(HeroId::SVEN, 150);
        // Held for W0: 1.75% of Sven's 680 current HP is the fractional 11.9.
        assert_eq!(f.hp(f.hero), Fixed::from_int(680));
        assert!(
            stats_of(&f.world, f.hero).damage > stats_of(&base_sven.world, base_sven.hero).damage,
            "Maul innate must work on non-Ursa hero body (Ability Draft)"
        );
        f.cast(0, 1, Target::None);
        f.step(12);
        assert!(
            f.world.modifiers.get(f.hero).is_some_and(|m| {
                m.active()
                    .any(|h| h.kind.effect_id() == EffectId::OVERPOWER)
            }),
            "Overpower must work on non-Ursa hero body (Ability Draft)"
        );
        f.world.cheats = true;
        f.order(
            0,
            Order::Cheat {
                cheat: Cheat::ResetHero,
            },
        );
        f.step(2);
        f.world.hash()
    };
    assert_eq!(run(), run(), "Ursa simulation must be bit-deterministic");
}

#[test]
fn overpower_spends_a_charge_on_each_attack_that_lands_on_a_building() {
    let mut f = ursa_arena(1500);
    set_ursa_skills(&mut f, 25, 0, 4, 0, 0);
    f.cast(0, 1, Target::None);
    f.step(12);
    let charges = |w: &World, u: Entity| {
        w.modifiers.get(u).and_then(|m| {
            m.active().find_map(|h| match h.kind {
                ModifierKind::Stacks {
                    effect: EffectId::OVERPOWER,
                    stacks,
                    ..
                } => Some(stacks),
                _ => None,
            })
        })
    };
    let before = charges(&f.world, f.hero).expect("Overpower active");
    let tower = f.world.spawn_unit(
        &bota_core::TOWERS[0],
        Team::Dire,
        f.mid + Vec2::from_ints(150, 0),
    );
    f.world.refresh_stats();
    f.world.perform_instant_attack(InstantAttackSpec {
        can_miss: false,
        ..InstantAttackSpec::with_procs(f.hero, tower)
    });
    f.step(1);
    assert_eq!(
        charges(&f.world, f.hero),
        Some(before - 1),
        "an attack landing on a tower spends an Overpower charge"
    );
}
