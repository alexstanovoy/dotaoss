//! End-to-end simulation tests for Shadow Demon (`npc_dota_hero_shadow_demon`, Dota 7.42).

use bota_core::ModifierKind;
use bota_proto::{
    AbilityId, AbilitySlot, Attribute, Cheat, DamageKind, EffectId, Fixed, HeroId, Inflictor,
    ItemId, Order, SlotId, TalentSlot, Target, Team, Vec2,
};

use super::hero_harness::{
    HeroTestFixture, damage_from, give_item, grant_scepter, grant_shard, push_attack_hit,
    spawn_creep, stats_of,
};
use crate::game::{InstantAttackSpec, Modifier, UnitOrder, wire_id};

#[test]
fn shadow_demon_l1_stats_and_innate_menace_match_742_vpk_and_replay() {
    let mut f = HeroTestFixture::new(HeroId::SHADOW_DEMON, 400);
    let st = stats_of(&f.world, f.hero);

    assert_eq!(st.primary, Some(Attribute::Intelligence));
    assert_eq!(st.attributes.strength, Fixed::from_int(23));
    assert_eq!(st.attributes.agility, Fixed::from_int(18));
    assert_eq!(st.attributes.intelligence, Fixed::from_int(22));
    assert_eq!(st.damage, 51);
    assert_eq!(st.damage_spread, 4);
    assert_eq!(st.move_speed, Fixed::from_int(290));
    assert_eq!(st.attack_range, Fixed::from_int(500));
    assert_eq!(st.projectile_speed, Some(Fixed::from_int(900)));
    assert_eq!(st.attack_time, 1700);
    assert_eq!(
        f.world
            .carried_level(f.hero, AbilityId::SHADOW_DEMON_MENACE),
        1
    );

    // Menace innate: attacks stack incoming damage amp on target; respects Break.
    let taken_before = stats_of(&f.world, f.foe).damage_taken_bp;
    push_attack_hit(&mut f.world, f.hero, f.foe, 20);
    assert!(f.has_effect(f.foe, EffectId::SHADOW_DEMON_MENACE));
    assert_eq!(
        stats_of(&f.world, f.foe).damage_taken_bp,
        taken_before + 200,
        "Level-one Menace adds exactly 2.0%"
    );

    f.world.level.insert(f.hero, crate::game::Level(2));
    push_attack_hit(&mut f.world, f.hero, f.foe, 20);
    assert_eq!(
        stats_of(&f.world, f.foe).damage_taken_bp,
        taken_before + 420
    );

    // Break prevents further Menace stacks.
    f.world.put_modifier(
        f.hero,
        Modifier::new(ModifierKind::Broken, None, None, Some(60)),
    );
    let taken_mid = stats_of(&f.world, f.foe).damage_taken_bp;
    push_attack_hit(&mut f.world, f.hero, f.foe, 20);
    assert_eq!(
        stats_of(&f.world, f.foe).damage_taken_bp,
        taken_mid,
        "Break must suppress Menace innate"
    );
}

#[test]
fn disruption_banishes_target_and_spawns_two_friendly_illusions_on_expiry() {
    for (level, bonus, outgoing_pct) in [(1, 15, 20), (2, 30, 30), (3, 45, 40), (4, 60, 50)] {
        check_disruption_illusions(level, bonus, outgoing_pct);
    }
}

fn check_disruption_illusions(level: u8, bonus: i16, outgoing_pct: i32) {
    let mut f = HeroTestFixture::new(HeroId::SHADOW_DEMON, 400);
    f.set_level_and_skills(f.hero, 7, [level, 1, 1, 1, 0, 1, 1]);
    f.world.put_modifier(
        f.hero,
        Modifier::new(ModifierKind::Disarmed, None, None, Some(600)),
    );
    f.world.put_modifier(
        f.foe,
        Modifier::new(ModifierKind::Disarmed, None, None, Some(600)),
    );

    // Cast Disruption on enemy hero `f.foe`.
    assert!(
        f.world
            .begin_ability(f.hero, AbilitySlot(0), Target::Unit(wire_id(f.foe)))
    );
    assert!(f.has_effect(f.foe, EffectId::SHADOW_DEMON_DISRUPTION));
    assert!(
        f.world.is_out_of_world(f.foe),
        "Disrupted target must be banished out of the world"
    );
    assert!(
        stats_of(&f.world, f.foe).invulnerable,
        "Disrupted target must be invulnerable"
    );

    // Step past 2.75s (83 ticks) so Disruption ends and spawns 2 illusions owned by Shadow Demon.
    f.step(90);
    assert!(!f.world.is_out_of_world(f.foe));
    let illusions: Vec<_> = f
        .world
        .entities
        .iter()
        .filter(|&e| {
            f.world.illusion.get(e).is_some_and(|i| i.owner() == f.hero)
                && f.world.team.get(e) == Some(&Team::Radiant)
        })
        .collect();
    assert_eq!(
        illusions.len(),
        2,
        "Disruption must spawn 2 illusions on Shadow Demon's team"
    );
    let target = stats_of(&f.world, f.foe);
    let expected_damage = target.damage + i32::from(bonus);
    for (earlier_hits, illusion) in illusions.into_iter().enumerate() {
        assert!(
            !f.has_effect(illusion, EffectId::SHADOW_DEMON_DISRUPTION),
            "Disruption illusion must not wear SHADOW_DEMON_DISRUPTION (would pause Disseminate)"
        );
        assert_eq!(
            f.world.stat_bonus.get(illusion).map_or(0, |b| b.damage),
            i32::from(bonus),
            "Disruption level {level} illusion bonus damage"
        );
        assert_eq!(
            stats_of(&f.world, illusion).damage,
            expected_damage,
            "Disruption level {level}"
        );
        let block = super::support::next_innate_block(&f.world, f.foe);
        // Pudge has 13/6 armor. Each earlier image hit applied one Menace stack from
        // the level-seven caster, worth 1.9% + 7 × 0.1% increased damage taken.
        let expected_hit = bota_core::Damage::whole(expected_damage)
            .percent(outgoing_pct)
            .subtract(bota_core::Damage::whole(block))
            .ratio(100, 113)
            .basis_points(10_000 + earlier_hits as i32 * 260)
            .ceil();
        f.world.perform_instant_attack(InstantAttackSpec {
            can_miss: false,
            ..InstantAttackSpec::plain(illusion, f.foe)
        });
        let events = f.world.step();
        assert_eq!(
            damage_from(&events, illusion, f.foe, None),
            Some(expected_hit),
            "Disruption level {level}"
        );
    }
}

#[test]
fn disseminate_shares_damage_to_nearby_enemies_without_looping() {
    let mut f = HeroTestFixture::new(HeroId::SHADOW_DEMON, 400);
    f.set_level_and_skills(f.hero, 7, [1, 4, 1, 1, 0, 1, 1]);
    f.world.put_modifier(
        f.hero,
        Modifier::new(ModifierKind::Disarmed, None, None, Some(600)),
    );
    f.world.put_modifier(
        f.foe,
        Modifier::new(ModifierKind::Disarmed, None, None, Some(600)),
    );
    let foe_pos = f.world.pos(f.foe).unwrap();
    let nearby_creep = spawn_creep(&mut f.world, Team::Dire, foe_pos + Vec2::from_ints(200, 0));

    // Cast L4 Disseminate (40% reflection, 675 radius) on `f.foe`.
    assert!(
        f.world
            .begin_ability(f.hero, AbilitySlot(1), Target::Unit(wire_id(f.foe)))
    );
    assert!(f.has_effect(f.foe, EffectId::SHADOW_DEMON_DISSEMINATE));

    let creep_hp_before = f.hp(nearby_creep);
    let foe_hp_before = f.hp(f.foe);
    let resist = stats_of(&f.world, f.foe).magic_resist_bp;
    f.world.push_spell_hit(
        Some(f.hero),
        AbilityId::SHADOW_POISON,
        f.foe,
        200,
        DamageKind::Magical,
        bota_core::rules::NOMINAL_BP,
    );
    f.step(1);
    let taken = |raw| {
        bota_core::Damage::whole(raw)
            .mitigate(DamageKind::Magical, Fixed::ZERO, resist)
            .health()
    };
    let shared = 200 * 40 / 100;
    assert_eq!(
        creep_hp_before - f.hp(nearby_creep),
        Fixed::from_int(shared)
    );
    assert_eq!(foe_hp_before - f.hp(f.foe), taken(200) + taken(shared));
}

#[test]
fn shadow_poison_stacks_exponentially_and_release_detonates_burst() {
    let mut f = HeroTestFixture::new(HeroId::SHADOW_DEMON, 400);
    f.set_level_and_skills(f.hero, 7, [1, 1, 4, 1, 0, 1, 1]);
    f.world.put_modifier(
        f.hero,
        Modifier::new(ModifierKind::Disarmed, None, None, Some(600)),
    );
    f.world.put_modifier(
        f.foe,
        Modifier::new(ModifierKind::Disarmed, None, None, Some(600)),
    );
    let foe_pos = f.world.pos(f.foe).unwrap();

    // Cast L4 Shadow Poison 3 times (stack_damage = 60 -> 3 stacks = 60 * 4 = 240 raw Magical burst).
    for _ in 0..3 {
        if let Some(book) = f.world.abilities.get_mut(f.hero) {
            for s in &mut book.slots {
                s.cooldown = 0;
            }
        }
        f.world.fill_pools(f.hero);
        assert!(
            f.world
                .begin_ability(f.hero, AbilitySlot(2), Target::Pos(foe_pos))
        );
        f.step(15); // wave travels 400 units at 1200 u/s (~10 ticks)
    }
    assert!(f.has_effect(f.foe, EffectId::SHADOW_DEMON_SHADOW_POISON));
    let hp_before_release = f.hp(f.foe);

    // Cast Shadow Poison Release (slot 3).
    assert!(f.world.begin_ability(f.hero, AbilitySlot(3), Target::None));
    f.step(2);
    assert!(!f.has_effect(f.foe, EffectId::SHADOW_DEMON_SHADOW_POISON));
    let burst_dealt = hp_before_release - f.hp(f.foe);
    // 240 raw Magical mitigated by ~27% hero MR (25% base + INT MR) -> ~175 damage.
    assert!(
        burst_dealt >= Fixed::from_int(165) && burst_dealt <= Fixed::from_int(185),
        "3-stack L4 Shadow Poison Release must deal ~175 Magical damage after MR, got {burst_dealt:?}"
    );
}

#[test]
fn demonic_purge_pierces_bkb_dispels_breaks_with_scepter_and_cleanse_heals_ally() {
    let mut f = HeroTestFixture::new(HeroId::SHADOW_DEMON, 400);
    f.set_level_and_skills(f.hero, 18, [4, 4, 4, 1, 1, 3, 1]);
    grant_scepter(&mut f.world, f.hero);
    grant_shard(&mut f.world, f.hero);
    f.world.put_modifier(
        f.hero,
        Modifier::new(ModifierKind::Disarmed, None, None, Some(600)),
    );
    f.world.put_modifier(
        f.foe,
        Modifier::new(ModifierKind::Disarmed, None, None, Some(600)),
    );
    // Give foe Debuff Immunity (BKB) + a basic-dispellable buff (Haste).
    f.world.put_modifier(
        f.foe,
        Modifier::new(ModifierKind::SpellImmunity, None, None, Some(200)),
    );
    f.world.put_modifier(
        f.foe,
        Modifier::new(
            ModifierKind::Hastened { pct: 50 },
            Some(f.foe),
            None,
            Some(200),
        ),
    );
    f.world.refresh_stats();

    // Cast L3 Demonic Purge (slot 5) on BKB'd enemy.
    let foe_hp_before = f.hp(f.foe);
    assert!(
        f.world
            .begin_ability(f.hero, AbilitySlot(5), Target::Unit(wire_id(f.foe)))
    );
    assert!(
        f.has_effect(f.foe, EffectId::SHADOW_DEMON_PURGE_SLOW),
        "Demonic Purge must pierce BKB"
    );
    assert!(
        f.world.broken(f.foe),
        "Scepter Demonic Purge must apply Break through BKB"
    );
    // Step past 5s (150 ticks) so end burst damage (550 Magical) fires.
    f.step(155);
    assert!(
        f.hp(f.foe) < foe_hp_before,
        "Demonic Purge must deal end Magical burst damage"
    );

    // Shard Demonic Cleanse (slot 4) is friendly-only and heals 425 at end.
    assert!(
        !f.world
            .begin_ability(f.hero, AbilitySlot(4), Target::Unit(wire_id(f.foe))),
        "Demonic Cleanse must reject enemy targets"
    );
    if let Some(h) = f.world.health.get_mut(f.hero) {
        h.hp = Fixed::from_int(300);
    }
    f.world.put_modifier(
        f.hero,
        Modifier::new(
            ModifierKind::StatMod {
                effect: EffectId::SHADOW_DEMON_DISSEMINATE,
                stackable: false,
                delta: bota_core::StatDelta::ZERO,
                flags: bota_core::ModFlags::NONE,
            },
            Some(f.foe),
            None,
            Some(150),
        ),
    );
    f.world.fill_pools(f.hero);
    if let Some(h) = f.world.health.get_mut(f.hero) {
        h.hp = Fixed::from_int(300);
    }
    let purge_charges_before = f.world.remaining_charges(f.hero, AbilityId::DEMONIC_PURGE);
    assert!(
        f.world
            .begin_ability(f.hero, AbilitySlot(4), Target::Unit(wire_id(f.hero))),
        "Shard Demonic Cleanse must succeed on self/ally on its own standalone cooldown"
    );
    assert_eq!(
        f.world.remaining_charges(f.hero, AbilityId::DEMONIC_PURGE),
        purge_charges_before,
        "Demonic Cleanse must not consume a Scepter Demonic Purge charge"
    );
    assert!(
        !f.has_effect(f.hero, EffectId::SHADOW_DEMON_DISSEMINATE),
        "Demonic Cleanse must basic-dispel debuffs"
    );
    let hp_before = f.hp(f.hero);
    f.step(145);
    let hp_mid = f.hp(f.hero);
    f.step(10);
    let hp_after = f.hp(f.hero);
    assert!(
        hp_after - hp_mid >= Fixed::from_int(400),
        "Demonic Cleanse must heal 425 HP on expiry: before={hp_before:?}, mid={hp_mid:?}, after={hp_after:?}"
    );
}

#[test]
fn demonic_cleanse_applies_the_casters_holy_locket_passive() {
    let mut f = HeroTestFixture::new(HeroId::SHADOW_DEMON, 400);
    f.set_level_and_skills(f.hero, 18, [4, 4, 4, 1, 1, 3, 1]);
    grant_shard(&mut f.world, f.hero);
    f.world.immortal_heroes = true;
    f.world.set_order(f.foe, UnitOrder::Stand);
    give_item(&mut f.world, f.hero, SlotId(0), ItemId::HOLY_LOCKET);
    let ally = f.spawn_seated(2, Team::Radiant, HeroId::AXE, (125, 0));
    f.world.health.get_mut(ally).unwrap().hp = Fixed::from_int(100);
    f.world.refresh_stats();
    assert!(
        f.world
            .cast_demonic_cleanse(f.hero, Target::Unit(wire_id(ally)))
            .is_some()
    );

    let heal = (0..180)
        .flat_map(|_| f.world.step())
        .find_map(|event| match event.kind() {
            bota_proto::EventKind::Healed {
                source: Some(source),
                target,
                amount,
                inflictor: Some(Inflictor::Ability(AbilityId::DEMONIC_CLEANSE)),
                ..
            } if source == wire_id(f.hero) && target == wire_id(ally) => Some(amount),
            _ => None,
        });
    assert_eq!(
        heal,
        Some(467),
        "425 health with 10% outgoing heal amplification"
    );
}

#[test]
fn purge_talent_applies_stacks_and_uses_the_talented_scepter_recharge() {
    let mut f = HeroTestFixture::new(HeroId::SHADOW_DEMON, 400);
    f.set_level_and_skills(f.hero, 25, [4, 4, 4, 1, 0, 3, 1]);
    grant_scepter(&mut f.world, f.hero);
    assert!(f.world.learn_talent(f.hero, TalentSlot(4)));
    assert!(f.world.learn_talent(f.hero, TalentSlot(7)));
    f.world.set_order(f.hero, UnitOrder::Stand);
    f.world.set_order(f.foe, UnitOrder::Stand);
    let foe = Target::Unit(wire_id(f.foe));
    assert!(f.world.begin_ability(f.hero, AbilitySlot(5), foe));
    let slot = f.world.abilities.get(f.hero).unwrap().slots[5];
    let (charges, restore_ticks) = f.world.project_ability_charges(f.hero, &slot);
    assert_eq!(charges, 1);
    assert_eq!(restore_ticks, 40 * 30);
    f.step(31);
    assert_eq!(f.world.shadow_demon.poison_tracks[0].stacks, 2);
    assert!(f.world.begin_ability(f.hero, AbilitySlot(5), foe));
    let slot = f.world.abilities.get(f.hero).unwrap().slots[5];
    let def = bota_core::ability_def(slot.id).expect("Demonic Purge def");
    let (charges, restore_ticks) = f.world.project_ability_charges(f.hero, &slot);
    assert_eq!(charges, 0);
    assert_eq!(f.world.cast_wait(f.hero, slot, def), restore_ticks);
    assert!(!f.world.begin_ability(f.hero, AbilitySlot(5), foe));
}

#[test]
fn allied_casts_complete_through_linkens_and_lotus() {
    let mut f = HeroTestFixture::new(HeroId::SHADOW_DEMON, 400);
    f.set_level_and_skills(f.hero, 6, [1, 1, 1, 1, 0, 1, 1]);
    let ally = f.spawn_seated(2, Team::Radiant, HeroId::SVEN, (200, 0));
    give_item(&mut f.world, ally, SlotId(2), ItemId::LINKENS_SPHERE);
    give_item(&mut f.world, ally, SlotId(2), ItemId::LOTUS_ORB);
    f.world.set_order(f.foe, UnitOrder::Stand);
    f.world.set_order(ally, UnitOrder::Stand);
    f.use_item_on(2, 1, ally);
    f.step(2);
    assert!(f.world.has_echo_shell(ally));

    f.cast(0, 1, Target::Unit(wire_id(ally)));
    f.step(15);
    assert!(f.has_effect(ally, EffectId::SHADOW_DEMON_DISSEMINATE));
    assert!(!f.has_effect(f.hero, EffectId::SHADOW_DEMON_DISSEMINATE));
    f.cast(0, 0, Target::Unit(wire_id(ally)));
    f.step(15);
    assert!(f.world.is_out_of_world(ally));
    assert!(!f.world.is_out_of_world(f.hero));
    assert_eq!(
        f.world.inventory.get(ally).unwrap().slots[0]
            .unwrap()
            .cooldown,
        0
    );

    grant_shard(&mut f.world, f.hero);
    f.world.fill_pools(f.hero);
    f.world.all_vision = false;
    f.world.settle();
    f.cast(0, 4, Target::Unit(wire_id(ally)));
    f.step(15);
    assert!(f.has_effect(ally, EffectId::SHADOW_DEMON_DEMONIC_CLEANSE));
}

#[test]
fn disruption_waits_for_debuff_immunity_and_uses_one_resisted_expiry() {
    let mut f = HeroTestFixture::new(HeroId::SHADOW_DEMON, 350);
    f.set_level_and_skills(f.hero, 6, [1, 1, 1, 1, 0, 1, 1]);
    f.world.set_order(f.foe, UnitOrder::Hold);
    f.world.put_modifier(
        f.foe,
        Modifier::new(ModifierKind::SpellImmunity, None, None, Some(20)),
    );
    f.world.put_modifier(
        f.foe,
        Modifier::new(
            ModifierKind::StatMod {
                effect: EffectId::WEAVER_SHUKUCHI,
                stackable: false,
                delta: bota_core::StatDelta {
                    status_resist_pct: 50,
                    ..bota_core::StatDelta::ZERO
                },
                flags: bota_core::ModFlags::NONE,
            },
            Some(f.foe),
            None,
            Some(100),
        ),
    );
    f.world.settle();
    assert!(
        f.world
            .begin_ability(f.hero, AbilitySlot(0), Target::Unit(wire_id(f.foe)))
    );
    assert!(!f.world.is_out_of_world(f.foe));
    assert_eq!(f.world.orders.get(f.foe).unwrap().current, UnitOrder::Hold);
    let duration = f
        .world
        .modifiers
        .get(f.foe)
        .unwrap()
        .active()
        .find(|held| held.kind.effect_id() == EffectId::SHADOW_DEMON_DISRUPTION)
        .unwrap()
        .ticks_left
        .unwrap();
    // Banish ignores Status Resistance (COMB-14): full 2.75s = 83 ticks despite 50% SR.
    assert_eq!(duration, 83);
    f.step(19);
    assert!(!f.world.is_out_of_world(f.foe));
    f.step(1);
    assert!(f.world.is_out_of_world(f.foe));
    assert_eq!(f.world.orders.get(f.foe).unwrap().current, UnitOrder::Stand);
    f.step(duration - 21);
    assert!(f.world.is_out_of_world(f.foe));
    f.step(1);
    assert!(!f.world.is_out_of_world(f.foe));
    assert_eq!(
        f.world
            .entities
            .iter()
            .filter(|&unit| f
                .world
                .illusion
                .get(unit)
                .is_some_and(|i| i.owner() == f.hero))
            .count(),
        2
    );
}

#[test]
fn disrupted_enemy_takes_poison_and_can_be_purged_in_fog_mode() {
    let mut f = HeroTestFixture::new(HeroId::SHADOW_DEMON, 350);
    f.set_level_and_skills(f.hero, 18, [4, 4, 4, 1, 0, 3, 1]);
    f.world.all_vision = false;
    f.world.set_order(f.hero, UnitOrder::Stand);
    f.world.set_order(f.foe, UnitOrder::Stand);
    f.world.settle();
    let foe = Target::Unit(wire_id(f.foe));
    let at = f.pos(f.foe);
    assert!(f.world.begin_ability(f.hero, AbilitySlot(0), foe));
    assert!(
        f.world
            .begin_ability(f.hero, AbilitySlot(2), Target::Pos(at))
    );
    let hp = f.hp(f.foe);
    f.step(12);
    assert!(f.world.is_out_of_world(f.foe));
    assert!(f.hp(f.foe) < hp);
    assert!(f.has_effect(f.foe, EffectId::SHADOW_DEMON_SHADOW_POISON));
    f.cast(0, 3, Target::None);
    f.step(12);
    assert!(f.world.is_out_of_world(f.foe));
    assert!(!f.has_effect(f.foe, EffectId::SHADOW_DEMON_SHADOW_POISON));
    assert!(f.hp(f.foe) < hp - Fixed::from_int(65));

    assert!(!f.world.shows(Team::Radiant, f.foe));
    let purge = Order::Cast {
        slot: super::hero_harness::button_of_book_slot(&f.world, 0, 5),
        target: foe,
    };
    assert_eq!(f.world.validate_order(SlotId(0), None, &purge), Ok(()));
    f.order(0, purge);
    f.step(15);
    assert!(f.world.is_out_of_world(f.foe));
    assert!(f.has_effect(f.foe, EffectId::SHADOW_DEMON_PURGE_SLOW));
}

#[test]
fn purge_reflection_uses_no_reflector_charges_and_linkens_still_spends_original() {
    let mut f = HeroTestFixture::new(HeroId::SHADOW_DEMON, 400);
    let reflector = f.spawn_seated(2, Team::Dire, HeroId::SHADOW_DEMON, (330, 120));
    let decoy = f.spawn_seated(3, Team::Radiant, HeroId::SVEN, (200, 0));
    f.set_level_and_skills(f.hero, 18, [4, 4, 4, 1, 0, 3, 1]);
    f.set_level_and_skills(reflector, 18, [4, 4, 4, 1, 0, 3, 1]);
    for (unit, slot) in [(f.hero, 0), (reflector, 2)] {
        f.world.seats[slot].upgrades.scepter_blessing = true;
        grant_shard(&mut f.world, unit);
        f.world.fill_pools(unit);
    }
    give_item(&mut f.world, reflector, SlotId(2), ItemId::LINKENS_SPHERE);
    give_item(&mut f.world, reflector, SlotId(2), ItemId::LOTUS_ORB);
    for unit in [f.hero, reflector, decoy, f.foe] {
        f.world.set_order(unit, UnitOrder::Stand);
    }
    f.world.settle();
    for _ in 0..2 {
        assert!(
            f.world
                .begin_ability(reflector, AbilitySlot(5), Target::Unit(wire_id(decoy)))
        );
        f.step(1);
    }
    assert_eq!(
        f.world
            .remaining_charges(reflector, AbilityId::DEMONIC_PURGE),
        Some(0)
    );
    f.use_item_on(2, 1, reflector);
    f.step(2);
    assert!(f.world.has_echo_shell(reflector));
    let wait = |world: &crate::game::World, unit, idx: usize| {
        let slot = world.abilities.get(unit).unwrap().slots[idx];
        let def = bota_core::ability_def(slot.id).expect("ability def");
        world.cast_wait(unit, slot, def)
    };
    let cooldown = wait(&f.world, reflector, 5);
    let started = f.world.tick;
    let purge = Order::Cast {
        slot: AbilitySlot(5),
        target: Target::Unit(wire_id(reflector)),
    };
    assert_eq!(f.world.validate_order(SlotId(0), None, &purge), Ok(()));
    f.order(0, purge);
    f.step(15);
    assert!(f.has_effect(f.hero, EffectId::SHADOW_DEMON_PURGE_SLOW));
    assert!(!f.has_effect(reflector, EffectId::SHADOW_DEMON_PURGE_SLOW));
    assert_eq!(
        f.world
            .remaining_charges(reflector, AbilityId::DEMONIC_PURGE),
        Some(0)
    );
    assert_eq!(
        f.world.remaining_charges(f.hero, AbilityId::DEMONIC_PURGE),
        Some(1)
    );
    assert_eq!(
        wait(&f.world, reflector, 5),
        cooldown - (f.world.tick - started)
    );
    // 7.42a: Demonic Cleanse has its own standalone cooldown and does not share Purge's Scepter charges.
    assert_eq!(wait(&f.world, reflector, 4), 0);
}

#[test]
fn shadow_poison_wave_vision_follows_the_wave_for_its_side() {
    let mut f = HeroTestFixture::new(HeroId::SHADOW_DEMON, -1_350);
    f.set_level_and_skills(f.hero, 6, [1, 1, 1, 1, 0, 1, 1]);
    f.world.all_vision = false;
    f.world.set_order(f.hero, UnitOrder::Stand);
    f.world.set_order(f.foe, UnitOrder::Stand);
    f.world.settle();
    let destination = f.mid + Vec2::from_ints(1_500, 0);
    let at = f.mid + Vec2::from_ints(1_360, 115);
    let witness = spawn_creep(&mut f.world, Team::Neutral, at);
    f.world.set_order(witness, UnitOrder::Stand);
    f.world.settle();
    let sees_witness = |world: &crate::game::World, team| {
        let message = bota_proto::ServerMsg::Snapshot {
            view: world.view(team),
        };
        let frame = bota_proto::encode_frame_to_vec(&message).unwrap();
        let bota_proto::ServerMsg::Snapshot { view } =
            bota_proto::decode_payload(&frame[bota_proto::LEN_PREFIX..]).unwrap()
        else {
            panic!("snapshot");
        };
        view.units.iter().any(|unit| unit.id == wire_id(witness))
    };
    assert!(!sees_witness(&f.world, Team::Radiant));

    assert!(!f.world.can_see_point(Team::Radiant, at));
    f.cast(0, 2, Target::Pos(destination));
    for _ in 0..48 {
        if f.world
            .ground_wave
            .iter()
            .any(|(entity, _)| f.pos(entity).within(at, Fixed::from_int(175)))
        {
            break;
        }
        f.step(1);
    }
    assert!(
        f.world
            .ground_wave
            .iter()
            .any(|(entity, _)| f.pos(entity).within(at, Fixed::from_int(175)))
    );
    assert!(f.world.can_see_point(Team::Radiant, at));
    assert!(!f.world.can_see_point(Team::Dire, at));
    assert!(sees_witness(&f.world, Team::Radiant));
    assert!(!sees_witness(&f.world, Team::Dire));
    f.step(16);
    assert!(!f.world.can_see_point(Team::Radiant, at));
}

#[test]
fn disseminate_respects_avatar_and_ignores_reflection_and_hp_removal() {
    let mut f = HeroTestFixture::new(HeroId::SHADOW_DEMON, 400);
    f.set_level_and_skills(f.hero, 7, [1, 4, 1, 1, 0, 1, 1]);
    f.world.set_order(f.hero, UnitOrder::Stand);
    f.world.set_order(f.foe, UnitOrder::Stand);
    let ally = f.spawn_seated(2, Team::Radiant, HeroId::SVEN, (320, 0));
    f.world.set_order(ally, UnitOrder::Stand);
    let creep = spawn_creep(&mut f.world, Team::Dire, f.mid + Vec2::from_ints(480, 160));
    let bkb = bota_core::item_by_key("item_black_king_bar").expect("Black King Bar");
    give_item(&mut f.world, f.foe, SlotId(1), bkb);
    f.use_item(1, 0, Target::None);
    assert!(stats_of(&f.world, f.foe).spell_immune);
    assert!(
        f.world
            .begin_ability(f.hero, AbilitySlot(1), Target::Unit(wire_id(ally)))
    );
    let protected = f.hp(f.foe);
    let before = f.hp(creep);
    f.world
        .push_reflected_hit(Some(f.foe), ally, 100, DamageKind::Pure, None);
    let mut removal = crate::game::Hit::spell(
        None,
        None,
        ally,
        100,
        DamageKind::Pure,
        bota_core::rules::NOMINAL_BP,
    );
    removal.removal = true;
    f.world.hits.push_back(removal);
    f.step(1);
    assert_eq!(f.hp(creep), before);
    f.world
        .push_hit(Some(f.foe), ally, 100, DamageKind::Pure, None);
    f.step(1);
    assert_eq!(before - f.hp(creep), Fixed::from_int(40));
    assert_eq!(f.hp(f.foe), protected);
}

#[test]
fn shadow_poison_release_and_teardown_keep_other_casters_stacks() {
    let mut f = HeroTestFixture::new(HeroId::SHADOW_DEMON, 400);
    let other = f.spawn_seated(2, Team::Radiant, HeroId::SHADOW_DEMON, (0, 130));
    for caster in [f.hero, other] {
        f.set_level_and_skills(caster, 7, [1, 1, 4, 1, 0, 1, 1]);
        f.world.set_order(caster, UnitOrder::Stand);
        assert!(
            f.world
                .begin_ability(caster, AbilitySlot(2), Target::Pos(f.pos(f.foe)))
        );
    }
    f.world.set_order(f.foe, UnitOrder::Stand);
    f.step(15);
    let tracks = &f.world.shadow_demon.poison_tracks;
    assert_eq!(tracks.len(), 2);
    assert!(tracks.iter().all(|track| track.stacks == 1));
    assert!(f.world.begin_ability(f.hero, AbilitySlot(3), Target::None));
    assert!(!f.has_modifier(f.foe, |m| {
        m.kind.effect_id() == EffectId::SHADOW_DEMON_SHADOW_POISON && m.source == Some(f.hero)
    }));
    assert!(f.has_modifier(f.foe, |m| {
        m.kind.effect_id() == EffectId::SHADOW_DEMON_SHADOW_POISON && m.source == Some(other)
    }));
    f.world.despawn(other);
    assert!(!f.has_effect(f.foe, EffectId::SHADOW_DEMON_SHADOW_POISON));
    assert!(f.world.shadow_demon.poison_tracks.is_empty());
}

#[test]
fn shadow_poison_release_and_demonic_purge_use_spell_amplification() {
    let mut f = HeroTestFixture::new(HeroId::SHADOW_DEMON, 350);
    f.set_level_and_skills(f.hero, 18, [4, 4, 4, 1, 0, 3, 1]);
    give_item(&mut f.world, f.hero, SlotId(0), ItemId::KAYA);
    f.world.fill_pools(f.hero);
    f.world.set_order(f.hero, UnitOrder::Stand);
    f.world.set_order(f.foe, UnitOrder::Stand);
    let amp = stats_of(&f.world, f.hero).spell_damage_amp_bp(DamageKind::Magical);
    let resist = stats_of(&f.world, f.foe).magic_resist_bp;
    assert!(amp > bota_core::rules::NOMINAL_BP);
    let amplified = |raw| {
        bota_core::Damage::whole(raw)
            .basis_points(amp)
            .mitigate(DamageKind::Magical, Fixed::ZERO, resist)
            .ceil()
    };

    assert!(
        f.world
            .begin_ability(f.hero, AbilitySlot(2), Target::Pos(f.pos(f.foe)))
    );
    f.step(12);
    assert!(f.has_effect(f.foe, EffectId::SHADOW_DEMON_SHADOW_POISON));
    assert!(f.world.begin_ability(f.hero, AbilitySlot(3), Target::None));
    let events = f.world.step();
    assert_eq!(
        damage_from(
            &events,
            f.hero,
            f.foe,
            Some(Inflictor::Ability(AbilityId::SHADOW_POISON))
        ),
        Some(amplified(60)),
    );

    assert!(
        f.world
            .begin_ability(f.hero, AbilitySlot(5), Target::Unit(wire_id(f.foe)))
    );
    f.step(149);
    let events = f.world.step();
    assert_eq!(
        damage_from(
            &events,
            f.hero,
            f.foe,
            Some(Inflictor::Ability(AbilityId::DEMONIC_PURGE))
        ),
        Some(amplified(550)),
    );
}

#[test]
fn refresher_and_refresh_cheat_restore_both_shadow_demon_charge_pools() {
    for cheat in [false, true] {
        let mut f = charged_shadow_demon();
        give_item(
            &mut f.world,
            f.hero,
            SlotId(0),
            bota_core::item_by_key("item_refresher").unwrap(),
        );
        let foe = Target::Unit(wire_id(f.foe));
        for attempt in 0..2 {
            assert!(f.world.begin_ability(f.hero, AbilitySlot(0), foe));
            assert!(f.world.begin_ability(f.hero, AbilitySlot(5), foe));
            if attempt == 0 {
                f.step(84);
            }
        }
        assert_eq!(
            f.world.remaining_charges(f.hero, AbilityId::DISRUPTION),
            Some(0)
        );
        assert_eq!(
            f.world.remaining_charges(f.hero, AbilityId::DEMONIC_PURGE),
            Some(0)
        );
        if cheat {
            f.order(
                0,
                Order::Cheat {
                    cheat: Cheat::Refresh,
                },
            );
        } else {
            f.use_item(0, 0, Target::None);
            f.step(2);
        }
        for slot_idx in [0, 5] {
            let slot = f.world.abilities.get(f.hero).unwrap().slots[slot_idx];
            let def = bota_core::ability_def(slot.id).expect("ability def");
            assert_eq!(f.world.cast_wait(f.hero, slot, def), 0);
            assert_eq!(f.world.project_ability_charges(f.hero, &slot), (2, 0));
        }
        // 7.42a: Demonic Cleanse has a standalone cooldown rather than sharing Purge's Scepter charges.
        let cleanse_slot = f.world.abilities.get(f.hero).unwrap().slots[4];
        let cleanse_def = bota_core::ability_def(cleanse_slot.id).expect("ability def");
        assert_eq!(f.world.cast_wait(f.hero, cleanse_slot, cleanse_def), 0);
        assert_eq!(
            f.world.project_ability_charges(f.hero, &cleanse_slot),
            (0, 0)
        );

        f.step(84);
        f.world.fill_pools(f.hero);
        assert!(f.world.begin_ability(f.hero, AbilitySlot(0), foe));
        assert!(f.world.begin_ability(f.hero, AbilitySlot(5), foe));
        assert_eq!(
            f.world.remaining_charges(f.hero, AbilityId::DISRUPTION),
            Some(1)
        );
        assert_eq!(
            f.world.remaining_charges(f.hero, AbilityId::DEMONIC_PURGE),
            Some(1)
        );
    }
}

#[test]
fn wtf_keeps_shadow_demon_charges_free_for_repeated_casts() {
    let mut f = charged_shadow_demon();
    f.order(
        0,
        Order::Cheat {
            cheat: Cheat::Wtf { on: true },
        },
    );
    let foe = Target::Unit(wire_id(f.foe));
    let own = Target::Unit(wire_id(f.hero));
    for _ in 0..3 {
        assert!(f.world.begin_ability(f.hero, AbilitySlot(0), foe));
        assert!(f.world.begin_ability(f.hero, AbilitySlot(5), foe));
        assert!(f.world.begin_ability(f.hero, AbilitySlot(4), own));
        f.step(84);
    }
    assert!(f.world.death_prophet.charges.is_empty());
    assert_eq!(
        f.world.remaining_charges(f.hero, AbilityId::DISRUPTION),
        Some(2)
    );
    assert_eq!(
        f.world.remaining_charges(f.hero, AbilityId::DEMONIC_PURGE),
        Some(2)
    );
}

fn charged_shadow_demon() -> HeroTestFixture {
    let mut f = HeroTestFixture::new(HeroId::SHADOW_DEMON, 350);
    f.world.cheats = true;
    f.set_level_and_skills(f.hero, 25, [4, 4, 4, 1, 0, 3, 1]);
    assert!(f.world.learn_talent(f.hero, TalentSlot(6)));
    grant_scepter(&mut f.world, f.hero);
    grant_shard(&mut f.world, f.hero);
    f.world.set_order(f.hero, UnitOrder::Stand);
    f.world.set_order(f.foe, UnitOrder::Stand);
    f
}

#[test]
fn disruption_hides_the_banished_hero() {
    let mut f = HeroTestFixture::new(HeroId::SHADOW_DEMON, 400);
    f.world.all_vision = false;
    f.world.refresh_sight();
    f.set_level_and_skills(f.hero, 1, [1, 0, 0, 0, 0, 0, 0]);
    assert!(
        f.world
            .begin_ability(f.hero, AbilitySlot(0), Target::Unit(wire_id(f.foe)))
    );
    let stats = f.world.stats.get(f.foe).unwrap();
    assert!(stats.hides && stats.true_sight_immune);
    f.step(1);
    assert!(!f.world.shows(Team::Radiant, f.foe));
}
