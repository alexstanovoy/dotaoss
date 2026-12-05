//! End-to-end tests for Marci (`npc_dota_hero_marci`).

use bota_core::{ModifierKind as Mk, rules as r};
use bota_proto::{
    AbilityId as Ab, AbilitySlot, EffectId as Ef, Fixed, HeroId, ItemId, Order, RejectReason,
    SlotId, TalentSlot, Target, Team, Vec2,
};

use super::hero_harness::{HeroTestFixture, give_item, grant_scepter, grant_shard};
use crate::game::{Entity, World, wire_id};

fn set_marci_skills(f: &mut HeroTestFixture, hero_level: u8, q: u8, w: u8, e: u8, r_lvl: u8) {
    let skills: Vec<u8> = f
        .world
        .abilities
        .get(f.hero)
        .map(|book| {
            book.slots
                .iter()
                .map(|slot| match slot.id {
                    Ab::MARCI_DISPOSE => q,
                    Ab::MARCI_REBOUND => w,
                    Ab::MARCI_BODYGUARD => e,
                    Ab::MARCI_UNLEASH => r_lvl,
                    _ => slot.level,
                })
                .collect()
        })
        .unwrap_or_default();
    f.set_level_and_skills(f.hero, hero_level, &skills);
}

fn learn_slot(world: &mut World, hero: Entity, slot: u8) {
    let book = world.abilities.get_mut(hero).expect("book");
    book.talents = book.talents.with(TalentSlot(slot));
    world.refresh_stats();
}

fn reset_cds(world: &mut World, hero: Entity) {
    if let Some(book) = world.abilities.get_mut(hero) {
        for slot in &mut book.slots {
            slot.cooldown = 0;
        }
    }
}

#[test]
fn marci_spawn_stats_and_special_delivery_innate() {
    let mut f = HeroTestFixture::new(HeroId::MARCI, 500);
    let s1 = f.world.stats.get(f.hero).copied().unwrap();
    assert_eq!(s1.attributes.strength, Fixed::from_int(23));
    assert_eq!(s1.attributes.agility, Fixed::from_int(22));
    assert_eq!(s1.attributes.intelligence, Fixed::from_int(19));
    assert_eq!(s1.move_speed, Fixed::from_int(315));
    assert_eq!(f.world.carried_level(f.hero, Ab::MARCI_SPECIAL_DELIVERY), 1);

    f.spawn_seated(2, Team::Radiant, HeroId::SVEN, (100, 0));
    f.world.stand_up_courier(2);
    f.world.stand_up_courier(1);
    f.world.refresh_stats();
    let allied_courier = f.world.seats[2].courier.unwrap();
    let enemy_courier = f.world.seats[1].courier.unwrap();
    assert_eq!(f.world.level.get(allied_courier).unwrap().0, 4);
    assert_eq!(f.world.level.get(enemy_courier).unwrap().0, 1);
    f.world.seats[1].level = 4;
    f.world.level_courier(1);
    f.world.refresh_stats();
    assert_eq!(
        f.max_hp(allied_courier) - f.max_hp(enemy_courier),
        Fixed::from_int(bota_core::QUARTERS_A_PIP)
    );

    // Special Delivery grants +3 courier levels (starts flying at L4 when Marci is L1).
    f.world.stand_up_courier(0);
    let courier = f.world.seats[0].courier.expect("courier");
    assert_eq!(f.world.level.get(courier).unwrap().0, 4);
    assert!(f.world.wears(courier, Mk::Flying));

    // Active Special Delivery teleports the courier to Marci.
    f.world.set_order(f.hero, crate::game::UnitOrder::Stand);
    f.world.set_order(f.foe, crate::game::UnitOrder::Stand);
    let marci_pos = f.pos(f.hero);
    let home = f.pos(courier);
    f.cast(0, 3, Target::None);
    f.step(40);
    assert!(f.pos(courier).within(marci_pos, r::units(200)));
    assert_eq!(
        f.world.errand.get(courier),
        Some(&crate::game::Errand::None)
    );
    f.world.transform.get_mut(courier).unwrap().pos = home;
    let cargo =
        crate::game::ItemStack::bought(ItemId::MAGIC_STICK, SlotId(0), f.world.tick).unwrap();
    assert!(f.world.seats[0].stash.receive(cargo));
    reset_cds(&mut f.world, f.hero);
    f.cast(0, 3, Target::None);
    f.step(40);
    assert!(
        f.world
            .inventory
            .get(f.hero)
            .unwrap()
            .held()
            .any(|stack| stack.id == ItemId::MAGIC_STICK)
    );
    assert_eq!(
        f.world.errand.get(courier),
        Some(&crate::game::Errand::GoingHome)
    );
}

#[test]
fn dispose_throws_enemy_behind_marci_damages_slows_and_respects_linkens() {
    let mut f = HeroTestFixture::new(HeroId::MARCI, 150);
    set_marci_skills(&mut f, 7, 4, 0, 0, 0);
    let marci_pos = f.pos(f.hero);
    let foe_before = f.pos(f.foe);

    f.cast(0, 0, Target::Unit(wire_id(f.foe)));
    let damage = f.step_hits_of(30, f.foe, bota_proto::Inflictor::Ability(Ab::MARCI_DISPOSE));

    // Enemy thrown to the opposite side of Marci, damaged, and slowed.
    let foe_after = f.pos(f.foe);
    assert!(
        (foe_after.x < marci_pos.x) != (foe_before.x < marci_pos.x),
        "foe should be thrown behind Marci: before={foe_before:?}, marci={marci_pos:?}, after={foe_after:?}"
    );
    // Rank-four Dispose deals 330 Magical through 27% resistance.
    assert_eq!(damage, [241]);
    assert!(f.has_effect(f.foe, Ef::MARCI_DISPOSE_SLOW));
    // movement_slow_pct level 4 = 50 of Pudge's 280.
    assert_eq!(
        f.world.stats.get(f.foe).unwrap().move_speed,
        Fixed::from_int(140)
    );

    // Linken's Sphere blocks enemy Dispose.
    let foe2 = f.spawn_seated(2, Team::Dire, HeroId::SVEN, (140, 0));
    give_item(&mut f.world, foe2, SlotId(2), ItemId::LINKENS_SPHERE);
    f.world.refresh_stats();
    let foe2_pos = f.pos(foe2);
    reset_cds(&mut f.world, f.hero);
    f.cast(0, 0, Target::Unit(wire_id(foe2)));
    f.step(20);
    assert_eq!(f.pos(foe2), foe2_pos, "Linken's should block Dispose throw");
    assert!(!f.has_effect(foe2, Ef::MARCI_DISPOSE_SLOW));
}

#[test]
fn dispose_throws_ally_safely_without_damage() {
    let mut f = HeroTestFixture::new(HeroId::MARCI, 800);
    set_marci_skills(&mut f, 7, 4, 0, 0, 0);
    let ally = f.spawn_seated(2, Team::Radiant, HeroId::SVEN, (140, 0));
    let hp_before = f.hp(ally);
    let marci_pos = f.pos(f.hero);

    f.cast(0, 0, Target::Unit(wire_id(ally)));
    f.step(30);

    assert!(f.pos(ally).x < marci_pos.x);
    assert_eq!(f.hp(ally), hp_before);
    assert!(!f.has_effect(ally, Ef::MARCI_DISPOSE_SLOW));
}

#[test]
fn rebound_leaps_off_ally_stuns_damages_and_shard_targets_enemies() {
    let mut f = HeroTestFixture::new(HeroId::MARCI, 800);
    set_marci_skills(&mut f, 7, 0, 4, 0, 0);
    let ally = f.spawn_seated(2, Team::Radiant, HeroId::SVEN, (300, 0));
    // Place enemy near the landing point (300 + 750 = 1050).
    let target_foe = f.spawn_seated(3, Team::Dire, HeroId::LION, (1000, 0));

    f.cast(
        0,
        1,
        Target::VectorUnit {
            unit: wire_id(ally),
            end: f.pos(ally) + Vec2::from_ints(600, 0),
        },
    );
    let damage = f.step_hits_of(
        30,
        target_foe,
        bota_proto::Inflictor::Ability(Ab::MARCI_REBOUND),
    );

    assert!(f.has_effect(ally, Ef::MARCI_REBOUND_SPEED));
    // Rank-four Rebound deals 300 Magical through Lion’s 27.375% resistance.
    assert_eq!(damage, [218]);
    assert!(f.has_effect(target_foe, Ef::STUNNED));

    // Without Shard, cannot Rebound off an enemy; with Shard, can Rebound off enemy + self MS buff.
    let close_foe = f.spawn_seated(4, Team::Dire, HeroId::SVEN, (1400, 0));
    let close_pos = f.pos(close_foe);
    f.world.transform.get_mut(f.hero).unwrap().pos = Vec2 {
        x: close_pos.x - Fixed::from_int(300),
        y: close_pos.y,
    };
    reset_cds(&mut f.world, f.hero);
    f.world
        .apply_ability_mod(close_foe, Mk::Rooted, Some(f.hero), Ab::FROSTBITE, Some(90));
    f.world.ensure_stats(close_foe);
    f.step(1);
    let target = Target::VectorUnit {
        unit: wire_id(close_foe),
        end: close_pos + Vec2::from_ints(0, 250),
    };
    assert_eq!(
        f.world.check_order(
            SlotId(0),
            None,
            &Order::Cast {
                slot: AbilitySlot(1),
                target
            },
            false
        ),
        Err(RejectReason::WrongTargetKind),
    );
    grant_shard(&mut f.world, f.hero);
    f.world.apply_ability_mod(
        close_foe,
        Mk::EchoShell,
        Some(close_foe),
        Ab::SOULBIND,
        Some(90),
    );
    f.cast(0, 1, target);
    for _ in 0..12 {
        if f.world.push.contains(f.hero) {
            break;
        }
        f.step(1);
    }
    assert!(f.world.push.contains(f.hero));
    for _ in 0..24 {
        f.step(1);
        if !f.world.push.contains(f.hero) {
            break;
        }
    }
    assert!(f.has_effect(f.hero, Ef::MARCI_REBOUND_SPEED));
    assert_eq!(f.pos(close_foe), close_pos, "Rebound cannot be reflected");
    assert!(
        f.pos(f.hero)
            .within(close_pos + Vec2::from_ints(0, 250), r::units(40))
    );
}

#[test]
fn bodyguard_passive_and_active_barrier_dispel_and_counter_attack() {
    let mut f = HeroTestFixture::new(HeroId::MARCI, 120);
    set_marci_skills(&mut f, 25, 0, 0, 0, 0);
    let dmg_l0 = f.world.stats.get(f.hero).unwrap().damage;
    set_marci_skills(&mut f, 25, 0, 0, 4, 0);
    assert_eq!(
        f.world.check_order(
            SlotId(0),
            None,
            &Order::Cast {
                slot: AbilitySlot(2),
                target: Target::Unit(wire_id(f.hero)),
            },
            false
        ),
        Err(RejectReason::WrongTargetKind),
    );
    let s_l4 = f.world.stats.get(f.hero).copied().unwrap();
    assert!(s_l4.damage > dmg_l0);
    assert_eq!(s_l4.lifesteal_pct, 30);

    // L25 Left Talent enables Strong Dispel on Bodyguard cast.
    learn_slot(&mut f.world, f.hero, 6);
    let ally = f.spawn_seated(2, Team::Radiant, HeroId::SVEN, (100, 0));
    f.world
        .apply_ability_mod(ally, Mk::Stunned, Some(f.foe), Ab::STORM_BOLT, Some(150));
    assert!(f.has_effect(ally, Ef::STUNNED));

    f.cast(0, 2, Target::Unit(wire_id(ally)));
    f.step(15);

    assert!(!f.has_effect(ally, Ef::STUNNED), "L25L strong dispel");
    assert!(f.has_effect(ally, Ef::MARCI_BODYGUARDED));
    assert!(f.has_effect(ally, Ef::MARCI_BODYGUARD_BARRIER));
    assert!(f.has_effect(f.hero, Ef::MARCI_BODYGUARD_BARRIER));
    // Ally inherits 75% of 30% = 22% lifesteal.
    assert_eq!(f.world.stats.get(ally).unwrap().lifesteal_pct, 22);

    // 7.42a: Bodyguard no longer counter-attacks when an enemy attacks the guarded ally.
    f.world.set_order(f.hero, crate::game::UnitOrder::Stand);
    f.world.set_order(ally, crate::game::UnitOrder::Stand);
    let foe_hp_before = f.hp(f.foe);
    f.world
        .perform_instant_attack(crate::game::InstantAttackSpec::plain(f.foe, ally));
    f.step(3);
    assert!(
        f.hp(f.foe) >= foe_hp_before,
        "7.42a: Marci Bodyguard must NOT counter-attack enemy attacking guarded ally"
    );
}

#[test]
fn unleash_scepter_pulse_silences_and_level_25_talent_extends_on_kill() {
    let mut f = HeroTestFixture::new(HeroId::MARCI, 120);
    set_marci_skills(&mut f, 25, 4, 4, 4, 3);
    grant_scepter(&mut f.world, f.hero);
    learn_slot(&mut f.world, f.hero, 7); // L25R +6s Unleash extend on kill

    let ms_before = f.world.stats.get(f.hero).unwrap().move_speed;
    f.cast(0, 4, Target::None);
    f.step(10);

    assert!(f.has_effect(f.hero, Ef::MARCI_UNLEASH));
    assert!(f.has_effect(f.hero, Ef::MARCI_UNLEASH_FLURRY));
    // KV bonus_movespeed 15 (%) of Marci's 315 on cast.
    assert_eq!(ms_before, Fixed::from_int(315));
    assert!(
        (f.world.stats.get(f.hero).unwrap().move_speed - Fixed::from_ratio(1449, 4))
            .abs()
            .raw
            < 8
    );
    // Kept weak: how the Fury attack speed is capped or summed is not a KV number.
    assert!(f.world.stats.get(f.hero).unwrap().attack_speed >= Fixed::from_int(700));

    // A different spell sends a Scepter pulse from Marci.
    let ally = f.spawn_seated(3, Team::Radiant, HeroId::SVEN, (0, 125));
    let foe_hp_before = f.hp(f.foe);
    f.cast(0, 2, Target::Unit(wire_id(ally)));
    f.step(15);
    assert!(f.hp(f.foe) < foe_hp_before);
    assert!(f.has_effect(f.foe, Ef::MARCI_UNLEASH_PULSE_DEBUFF));
    assert!(f.has_effect(f.foe, Ef::MARCI_UNLEASH_PULSE_SILENCE));

    // L25R: killing an enemy hero extends Unleash duration by 6s (180 ticks).
    let rem_before = f
        .world
        .modifiers
        .get(f.hero)
        .unwrap()
        .active()
        .find(|h| h.kind.effect_id() == Ef::MARCI_UNLEASH)
        .and_then(|h| h.ticks_left)
        .unwrap();
    f.world.kill_by_hp_removal(f.hero, f.foe);
    let rem_after = f
        .world
        .modifiers
        .get(f.hero)
        .unwrap()
        .active()
        .find(|h| h.kind.effect_id() == Ef::MARCI_UNLEASH)
        .and_then(|h| h.ticks_left)
        .unwrap();
    assert_eq!(
        rem_after,
        rem_before + 180,
        "extend_duration 6s = 180 ticks"
    );
}

#[test]
fn unleash_five_normal_attacks_exceed_the_speed_cap_and_pause_in_recovery() {
    let mut f = HeroTestFixture::new(HeroId::MARCI, 1100);
    set_marci_skills(&mut f, 25, 0, 0, 0, 3);
    f.cast(0, 4, Target::None);
    f.step(10);
    assert_eq!(f.world.marci.unleashes[0].charges_left, 5);
    let foe2 = f.spawn_seated(2, Team::Dire, HeroId::SVEN, (120, 40));
    f.set_level_and_skills(foe2, 30, [0, 0, 0, 0]);
    f.world.set_order(foe2, crate::game::UnitOrder::Stand);
    let witness = f.spawn_seated(3, Team::Dire, HeroId::LION, (920, 30));
    f.world.set_order(witness, crate::game::UnitOrder::Stand);
    f.order(
        0,
        Order::Attack {
            target: Target::Unit(wire_id(foe2)),
        },
    );
    let mut hit_ticks = Vec::new();
    let mut charges = 5;
    for _ in 0..45 {
        f.step(1);
        let now = f.world.marci.unleashes[0].charges_left;
        if now < charges {
            charges = now;
            hit_ticks.push(f.world.tick);
        }
        if now == 0 {
            break;
        }
    }
    assert_eq!(
        hit_ticks.len(),
        5,
        "flurry hit ticks {hit_ticks:?}, target HP {:?}",
        f.hp(foe2)
    );
    assert!(
        hit_ticks[4] - hit_ticks[0] < 25,
        "flurry cadence: {hit_ticks:?}"
    );
    assert!(f.has_effect(f.hero, Ef::MARCI_UNLEASH_FLURRY_CD));
    assert!(f.has_effect(witness, Ef::MARCI_UNLEASH_PULSE_DEBUFF));
    let hp = f.hp(foe2);
    f.step(35);
    assert!(f.hp(foe2) >= hp, "normal attacks pause during recovery");
    f.step(20);
    assert!(f.hp(foe2) < hp, "flurry restarts after recovery");
}

#[test]
fn bodyguard_barrier_spends_one_pool_and_refills_from_actual_hero_damage() {
    use bota_proto::{DamageKind, Inflictor};
    let mut f = HeroTestFixture::new(HeroId::MARCI, 650);
    set_marci_skills(&mut f, 7, 0, 0, 4, 0);
    let ally = f.spawn_seated(2, Team::Radiant, HeroId::SVEN, (100, 0));
    f.cast(0, 2, Target::Unit(wire_id(ally)));
    f.step(12);
    let cast = Some(Inflictor::Ability(Ab::FINGER_OF_DEATH));
    let before = f.hp(ally);
    f.world
        .push_hit(Some(f.foe), f.hero, 200, DamageKind::Pure, cast);
    f.step(1);
    f.world
        .push_hit(Some(f.foe), ally, 150, DamageKind::Pure, cast);
    f.step(1);
    assert!(f.hp(ally) < before - Fixed::from_int(45));
    assert_eq!(f.world.marci.barriers[0].remaining, Fixed::ZERO);

    f.world
        .push_hit(Some(ally), f.foe, 50, DamageKind::Pure, cast);
    f.step(1);
    assert_eq!(f.world.marci.barriers[0].remaining, Fixed::ZERO);
    let hp = f.hp(f.foe);
    f.world
        .perform_instant_attack(crate::game::InstantAttackSpec::plain(f.hero, f.foe));
    let (orphans, triggers) = f.world.settle_hit_queue(None);
    assert!(orphans.is_empty());
    f.world.apply_hit_triggers(triggers);
    let damage = hp - f.hp(f.foe);
    assert!(
        damage > Fixed::ZERO,
        "Marci's attack damages the enemy hero"
    );
    let felt: Vec<_> = f.world.landed.drain(..).collect();
    let mut events = Vec::new();
    f.world.tell_of(&felt, &mut events);
    assert_eq!(
        super::hero_harness::damage_on(&events, f.foe),
        bota_core::Damage::fixed(damage).ceil(),
    );
    assert_eq!(f.world.marci.barriers[0].remaining, damage.scale_pct(30));
}

#[test]
fn rebound_carries_only_unrooted_allies_and_aborts_moved_anchor() {
    let mut f = HeroTestFixture::new(HeroId::MARCI, 1000);
    set_marci_skills(&mut f, 7, 0, 4, 0, 0);
    let ally = f.spawn_seated(2, Team::Radiant, HeroId::SVEN, (300, 0));
    let start = f.pos(ally);
    let aim = start + Vec2::from_ints(0, 350);
    let target = Target::VectorUnit {
        unit: wire_id(ally),
        end: aim,
    };
    f.order(
        0,
        Order::ToggleAuto {
            slot: AbilitySlot(1),
        },
    );
    f.cast(0, 1, target);
    f.step(30);
    assert!(f.pos(ally).within(aim, r::units(70)));

    f.world.transform.get_mut(f.hero).unwrap().pos = f.mid;
    f.world.transform.get_mut(ally).unwrap().pos = start;
    f.world
        .apply_ability_mod(ally, Mk::Rooted, Some(f.foe), Ab::FROSTBITE, Some(100));
    reset_cds(&mut f.world, f.hero);
    f.cast(0, 1, target);
    f.step(30);
    assert_eq!(f.pos(ally), start);
    assert!(f.pos(f.hero).within(aim, r::units(70)));

    f.world.transform.get_mut(f.hero).unwrap().pos = f.mid;
    reset_cds(&mut f.world, f.hero);
    f.cast(0, 1, target);
    for _ in 0..8 {
        if f.world.push.contains(f.hero) {
            break;
        }
        f.step(1);
    }
    assert!(f.world.push.contains(f.hero));
    f.world.transform.get_mut(ally).unwrap().pos = start + Vec2::from_ints(750, 0);
    f.step(1);
    assert!(!f.world.push.contains(f.hero));
    assert!(f.pos(f.hero).within(f.mid, r::units(200)));
}

#[test]
fn dispose_rejects_debuff_immune_movement_and_banish_interrupts_the_push() {
    let mut f = HeroTestFixture::new(HeroId::MARCI, 150);
    set_marci_skills(&mut f, 7, 4, 0, 0, 0);
    f.world.set_order(f.foe, crate::game::UnitOrder::Stand);
    let start = f.pos(f.foe);
    f.world.apply_ability_mod(
        f.foe,
        Mk::SpellImmunity,
        Some(f.foe),
        Ab::SOULBIND,
        Some(12),
    );
    f.world.ensure_stats(f.foe);
    f.cast(0, 0, Target::Unit(wire_id(f.foe)));
    f.step(10);
    assert!(!f.world.push.contains(f.foe));
    assert_eq!(f.pos(f.foe), start);

    f.step(10);
    reset_cds(&mut f.world, f.hero);
    f.cast(0, 0, Target::Unit(wire_id(f.foe)));
    for _ in 0..12 {
        if f.world.push.contains(f.foe) {
            break;
        }
        f.step(1);
    }
    assert!(f.world.push.contains(f.foe));
    f.world.put_modifier(
        f.foe,
        crate::game::Modifier::new(Mk::MantaPhase, Some(f.foe), None, Some(8)),
    );
    f.world.ensure_stats(f.foe);
    f.step(1);
    assert!(!f.world.push.contains(f.foe));
    assert!(f.pos(f.foe).x >= f.mid.x);
    assert!(!f.has_effect(f.foe, Ef::MARCI_DISPOSE_SLOW));
}
