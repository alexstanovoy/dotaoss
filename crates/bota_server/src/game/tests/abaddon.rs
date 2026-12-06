//! Abaddon (`npc_dota_hero_abaddon`) Dota 7.42 end-to-end tests.

use bota_core::{ModifierKind, rules};
use bota_proto::{
    AbilityId, Cheat, DamageKind, EffectId, Fixed, HeroId, Order, TalentSlot, Target, Team, Vec2,
};

use super::hero_harness::{HeroTestFixture, grant_scepter, grant_shard, spawn_creep, stats_of};
use crate::game::{Entity, Hit, Modifier, World, wire_id};
use bota_core::heroes::abaddon::data::{
    ABADDON_FROSTMOURNE_V as CURSE_OF_AVERNUS_V, ABADDON_WITHERING_MIST_V as WITHERING_MIST_V,
};

fn abaddon_arena(enemy_offset: i32) -> HeroTestFixture {
    HeroTestFixture::new(HeroId::ABADDON, enemy_offset)
}

fn set_abaddon_skills(f: &mut HeroTestFixture, hero_level: u8, q: u8, w: u8, e: u8, r: u8) {
    let skills: Vec<u8> = f
        .world
        .abilities
        .get(f.hero)
        .map(|book| {
            book.slots
                .iter()
                .map(|slot| match slot.id {
                    AbilityId::MIST_COIL => q,
                    AbilityId::APHOTIC_SHIELD => w,
                    AbilityId::CURSE_OF_AVERNUS => e,
                    AbilityId::BORROWED_TIME => r,
                    _ => slot.level,
                })
                .collect()
        })
        .unwrap_or_default();
    f.set_level_and_skills(f.hero, hero_level, &skills);
}

fn slot_of(world: &World, unit: Entity, id: AbilityId) -> u8 {
    world
        .abilities
        .get(unit)
        .and_then(|b| b.slots.iter().position(|s| s.id == id))
        .expect("ability slot") as u8
}

fn grant_talent(world: &mut World, hero: Entity, slot: u8) {
    let book = world.abilities.get_mut(hero).expect("book");
    book.talents = book.talents.with(TalentSlot(slot));
    world.refresh_stats();
}

/// Every blow landed over `ticks`, as (who took it, amount after armor and resistance).
fn step_damage(f: &mut HeroTestFixture, ticks: u32) -> Vec<(bota_proto::EntityId, i32)> {
    let mut blows = Vec::new();
    for _ in 0..ticks {
        for event in f.world.advance_trusted(&[]) {
            if let bota_proto::EventKind::Damaged { target, amount, .. } = event.kind() {
                blows.push((target, amount));
            }
        }
    }
    blows
}

fn taken_by(blows: &[(bota_proto::EntityId, i32)], unit: Entity) -> Vec<i32> {
    blows
        .iter()
        .filter(|(target, _)| *target == wire_id(unit))
        .map(|(_, amount)| *amount)
        .collect()
}

fn reset_cd_and_fill(f: &mut HeroTestFixture) {
    let hero = f.hero;
    if let Some(book) = f.world.abilities.get_mut(hero) {
        for s in &mut book.slots {
            s.cooldown = 0;
        }
    }
    f.world.fill_pools(hero);
}

#[test]
fn abaddon_base_stats_and_withering_mist_innate_scales_and_breaks() {
    let mut f = abaddon_arena(200);
    let st = stats_of(&f.world, f.hero);
    assert_eq!(st.attributes.strength.to_int(), 21);
    assert_eq!(st.attributes.agility.to_int(), 22);
    assert_eq!(st.attributes.intelligence.to_int(), 19);
    assert_eq!(st.move_speed.to_int(), 325);
    assert_eq!(st.primary, None);

    // Dealing damage to a wounded enemy applies Withering Mist heal reduction.
    f.world.health.get_mut(f.foe).expect("hp").hp = Fixed::from_int(300);
    f.world.hits.push_back(Hit::spell(
        Some(f.hero),
        None,
        f.foe,
        50,
        DamageKind::Pure,
        rules::NOMINAL_BP,
    ));
    f.step(1);
    assert!(
        f.world.has_effect(f.foe, EffectId::WITHERING_MIST),
        "Withering Mist must apply on enemy damage"
    );
    let base_restoration = stats_of(&f.world, f.foe).restoration_bp;
    assert!(
        base_restoration < rules::NOMINAL_BP,
        "Withering Mist must reduce enemy restoration ({base_restoration})"
    );

    // L15 Right talent (`special_bonus_unique_abaddon_6`, slot 3) increases heal reduction by +10%.
    grant_talent(&mut f.world, f.hero, 3);
    f.world.hits.push_back(Hit::spell(
        Some(f.hero),
        None,
        f.foe,
        10,
        DamageKind::Pure,
        rules::NOMINAL_BP,
    ));
    f.step(1);
    let talented_restoration = stats_of(&f.world, f.foe).restoration_bp;
    assert!(
        talented_restoration < base_restoration,
        "L15R talent must deepen Withering Mist heal reduction ({talented_restoration} < {base_restoration})"
    );

    // Item damage must NOT apply Withering Mist.
    f.world
        .remove_modifiers_where(f.foe, crate::game::RemovalReason::Teardown, |h| {
            h.kind.effect_id() == EffectId::WITHERING_MIST
        });
    f.world.hits.push_back(Hit::spell(
        Some(f.hero),
        Some(bota_proto::Inflictor::Item(bota_proto::ItemId::DAGON)),
        f.foe,
        50,
        DamageKind::Pure,
        rules::NOMINAL_BP,
    ));
    f.step(1);
    assert!(
        !f.world.has_effect(f.foe, EffectId::WITHERING_MIST),
        "Withering Mist must ignore item damage"
    );

    // Break disables Withering Mist.
    f.world
        .remove_modifiers_where(f.foe, crate::game::RemovalReason::Teardown, |h| {
            h.kind.effect_id() == EffectId::WITHERING_MIST
        });
    f.world.put_modifier(
        f.hero,
        Modifier::new(ModifierKind::Broken, None, None, Some(120)),
    );
    f.world.refresh_stats();
    f.world.hits.push_back(Hit::spell(
        Some(f.hero),
        None,
        f.foe,
        10,
        DamageKind::Pure,
        rules::NOMINAL_BP,
    ));
    f.step(1);
    assert!(
        !f.world.has_effect(f.foe, EffectId::WITHERING_MIST),
        "Withering Mist must respect Break"
    );
}

#[test]
fn mist_coil_damages_enemy_heals_ally_denies_self_and_scepter_aoe_attack() {
    let mut f = abaddon_arena(400);
    set_abaddon_skills(&mut f, 18, 4, 0, 4, 0);
    f.world.put_modifier(
        f.hero,
        Modifier::new(ModifierKind::Disarmed, None, None, Some(600)),
    );
    f.world.refresh_stats();

    let q_slot = slot_of(&f.world, f.hero, AbilityId::MIST_COIL);

    // Cannot target self.
    assert!(
        !f.world.begin_ability(
            f.hero,
            bota_proto::AbilitySlot(q_slot),
            Target::Unit(wire_id(f.hero))
        ),
        "Mist Coil cannot target self"
    );

    // Enemy target: deals self-damage, enemy Magical damage + slow.
    f.cast(0, q_slot, Target::Unit(wire_id(f.foe)));
    let blows = step_damage(&mut f, 25);
    // 40% of the 320 damage/heal at level 4 comes off Abaddon as it is.
    assert_eq!(
        taken_by(&blows, f.hero),
        [128],
        "Mist Coil must deal self-damage to caster"
    );
    // 320 through Pudge's 27 % magic resistance: 233.6, reported 234 (the real server: 234).
    assert_eq!(
        taken_by(&blows, f.foe),
        [234],
        "Mist Coil must deal Magical damage to enemy"
    );
    assert!(
        f.world.has_effect(f.foe, EffectId::MIST_COIL_EFFECT),
        "Mist Coil must slow enemy"
    );

    // Ally target: heals ally AND grants +60% move speed buff (non-harmful).
    let hero_pos = f.pos(f.hero);
    let ally = spawn_creep(
        &mut f.world,
        Team::Radiant,
        hero_pos + Vec2::from_ints(150, 0),
    );
    let ally_base_ms = stats_of(&f.world, ally).move_speed;
    f.world.health.get_mut(ally).expect("hp").hp = Fixed::from_int(100);
    reset_cd_and_fill(&mut f);
    f.cast(0, q_slot, Target::Unit(wire_id(ally)));
    f.step(20);
    // A creep also regenerates 0.5 HP a second: well under one HP over this window.
    assert_eq!(
        f.hp(ally).to_int(),
        100 + 320,
        "Mist Coil must heal ally for 320"
    );
    assert!(
        f.world.has_effect(ally, EffectId::MIST_COIL_ALLY_BUFF),
        "Mist Coil must grant ally +60% MS buff"
    );
    assert_eq!(ally_base_ms, Fixed::from_int(325));
    assert_eq!(
        stats_of(&f.world, ally).move_speed,
        Fixed::from_int(520),
        "Mist Coil ally buff must add 60% move speed"
    );

    // L10L talent (`special_bonus_unique_abaddon_7`, slot 0) adds +125 Mist Coil cast range (625 -> 750).
    assert_eq!(
        f.world
            .ability_cast_range(f.hero, AbilityId::MIST_COIL, 4, false),
        625
    );
    grant_talent(&mut f.world, f.hero, 0);
    assert_eq!(
        f.world
            .ability_cast_range(f.hero, AbilityId::MIST_COIL, 4, false),
        750,
        "L10L talent must add +125 Mist Coil cast range"
    );

    // BKB'd enemy still takes 7.42 Magical damage (mitigated), no slow.
    f.world
        .remove_modifiers_where(f.foe, crate::game::RemovalReason::Teardown, |_| true);
    f.world.put_modifier(
        f.foe,
        Modifier::new(ModifierKind::SpellImmunity, None, None, Some(180)),
    );
    f.world.refresh_stats();
    reset_cd_and_fill(&mut f);
    f.cast(0, q_slot, Target::Unit(wire_id(f.foe)));
    // 320 through 27 % and BKB's 60 % (29.2 % lands): 93.44, reported 94; the Scepter's instant
    // attack follows it.
    assert_eq!(
        taken_by(&step_damage(&mut f, 25), f.foe).first(),
        Some(&94),
        "Mist Coil Magical damage must hit BKB'd enemy under 7.42 rules"
    );
    assert!(
        f.world.has_effect(f.foe, EffectId::MIST_COIL_EFFECT),
        "Mist Coil slow attaches while immunity is active"
    );

    // Scepter: AoE Mist Coil + performs instant attack (applying Curse of Avernus) on enemies!
    f.world
        .remove_modifiers_where(f.foe, crate::game::RemovalReason::Teardown, |_| true);
    f.world
        .remove_modifiers_where(f.hero, crate::game::RemovalReason::Teardown, |_| true);
    f.world.fill_pools(f.foe);
    grant_scepter(&mut f.world, f.hero);
    let foe_pos = f.pos(f.foe);
    let extra_foe = spawn_creep(&mut f.world, Team::Dire, foe_pos + Vec2::from_ints(200, 0));
    let nearby_ally = spawn_creep(
        &mut f.world,
        Team::Radiant,
        foe_pos + Vec2::from_ints(150, 0),
    );
    f.world.health.get_mut(nearby_ally).expect("hp").hp = Fixed::from_int(100);
    reset_cd_and_fill(&mut f);
    f.cast(0, q_slot, Target::Unit(wire_id(f.foe)));
    let events: Vec<_> = (0..25).flat_map(|_| f.world.step()).collect();
    let coil_on_creep: Vec<_> = events
        .iter()
        .filter_map(|event| match event.kind() {
            bota_proto::EventKind::Damaged {
                target,
                amount,
                inflictor: Some(bota_proto::Inflictor::Ability(AbilityId::MIST_COIL)),
                ..
            } if target == wire_id(extra_foe) => Some(amount),
            _ => None,
        })
        .collect();
    // A creep resists no magic: the whole 320.
    assert_eq!(
        coil_on_creep,
        [320],
        "Scepter Mist Coil must hit secondary enemies in 400 AoE"
    );
    assert!(
        events.iter().any(|event| matches!(
            event.kind(),
            bota_proto::EventKind::Healed {
                target,
                amount: 320,
                inflictor: Some(bota_proto::Inflictor::Ability(AbilityId::MIST_COIL)),
                ..
            } if target == wire_id(nearby_ally)
        )),
        "Rank-four Scepter Coil heals the nearby injured ally for 320"
    );
    assert!(
        f.world.has_effect(f.foe, EffectId::CURSE_OF_AVERNUS_DEBUFF),
        "Scepter Mist Coil instant attack must apply Curse of Avernus"
    );

    // Self-cost cannot kill/deny Abaddon in Dota 7.42 (spares at 1 HP).
    reset_cd_and_fill(&mut f);
    f.world.fill_pools(f.foe);
    f.world.health.get_mut(f.hero).expect("hp").hp = Fixed::from_int(50);
    f.cast(0, q_slot, Target::Unit(wire_id(f.foe)));
    // The tick the self-cost lands it is spared at 1 HP.
    let mut hp_after_self_cost = None;
    for _ in 0..12 {
        let hurt = step_damage(&mut f, 1)
            .iter()
            .any(|(target, _)| *target == wire_id(f.hero));
        if hurt && hp_after_self_cost.is_none() {
            hp_after_self_cost = Some(f.hp(f.hero).to_int());
        }
    }
    assert!(f.world.alive(f.hero), "Mist Coil cannot kill Abaddon");
    assert_eq!(
        hp_after_self_cost,
        Some(1),
        "Mist Coil self-cost must spare Abaddon at 1 HP (cannot self-kill)"
    );

    // Health Cost ignores incoming damage amplification (e.g. +30% incoming amp still pays 128).
    reset_cd_and_fill(&mut f);
    f.world.fill_pools(f.foe);
    f.world.put_modifier(
        f.hero,
        Modifier::new(
            ModifierKind::stat_mod(
                EffectId::FLESH_GOLEM_PLAGUE,
                bota_core::StatDelta {
                    incoming_damage_pct: 30,
                    ..bota_core::StatDelta::ZERO
                },
                bota_core::ModFlags::NONE,
            ),
            Some(f.foe),
            None,
            Some(120),
        ),
    );
    f.world.refresh_stats();
    f.cast(0, q_slot, Target::Unit(wire_id(f.foe)));
    let coil_self_cost: Vec<i32> = (0..25)
        .flat_map(|_| f.world.advance_trusted(&[]))
        .filter_map(|event| match event.kind() {
            bota_proto::EventKind::Damaged {
                target,
                amount,
                inflictor: Some(bota_proto::Inflictor::Ability(AbilityId::MIST_COIL)),
                ..
            } if target == wire_id(f.hero) => Some(amount),
            _ => None,
        })
        .collect();
    assert_eq!(
        coil_self_cost,
        [128],
        "Mist Coil Health Cost must ignore incoming damage amplification"
    );
}

#[test]
fn aphotic_shield_friendly_only_strong_dispel_barrier_explosion_shard_and_charges() {
    let mut f = abaddon_arena(300);
    set_abaddon_skills(&mut f, 25, 0, 4, 0, 0);
    let w_slot = slot_of(&f.world, f.hero, AbilityId::APHOTIC_SHIELD);

    // Enemy target must be refused.
    assert!(
        !f.world.begin_ability(
            f.hero,
            bota_proto::AbilitySlot(w_slot),
            Target::Unit(wire_id(f.foe))
        ),
        "Aphotic Shield must refuse enemy target"
    );

    // Friendly ally with stun: Strong Dispel removes stun and applies Barrier.
    f.world.put_modifier(
        f.foe,
        Modifier::new(ModifierKind::Disarmed, None, None, Some(180)),
    );
    let hero_pos = f.pos(f.hero);
    let ally = spawn_creep(
        &mut f.world,
        Team::Radiant,
        hero_pos + Vec2::from_ints(120, 0),
    );
    f.world.put_modifier(
        ally,
        Modifier::new(ModifierKind::Stunned, Some(f.foe), None, Some(120)),
    );
    f.world.refresh_stats();
    assert!(f.world.held(ally));

    f.cast(0, w_slot, Target::Unit(wire_id(ally)));
    f.step(12);
    assert!(
        !f.world.held(ally),
        "Aphotic Shield must Strong Dispel stun"
    );
    assert!(
        f.world.has_effect(ally, EffectId::APHOTIC_SHIELD),
        "Aphotic Shield barrier must be active"
    );

    // Breaking the barrier absorbs damage and explodes for AoE Magical damage (hitting BKB'd foe!).
    f.world.put_modifier(
        f.foe,
        Modifier::new(ModifierKind::SpellImmunity, None, None, Some(180)),
    );
    f.world.refresh_stats();
    let ally_hp_before = f.hp(ally);
    f.world.hits.push_back(Hit::spell(
        Some(f.foe),
        None,
        ally,
        210,
        DamageKind::Pure,
        rules::NOMINAL_BP,
    ));
    let explosion = taken_by(&step_damage(&mut f, 2), f.foe);
    assert_eq!(
        f.hp(ally),
        ally_hp_before,
        "Aphotic Shield barrier must soak full 210 damage"
    );
    assert!(
        !f.world.has_effect(ally, EffectId::APHOTIC_SHIELD),
        "Depleted Aphotic Shield must be removed"
    );
    // The 210 absorbed explodes through 27 % and BKB's 60 % (29.2 % lands): 61.32, reported 62.
    assert_eq!(
        explosion,
        [62],
        "Aphotic Shield break explosion must deal Magical damage even to BKB'd enemies"
    );

    // Shard + L20R (+80 absorb) + L25L (2 charges): stronger explosion & 2 consecutive casts!
    f.world
        .remove_modifiers_where(f.foe, crate::game::RemovalReason::Teardown, |_| true);
    grant_shard(&mut f.world, f.hero);
    grant_talent(&mut f.world, f.hero, 5); // L20R: +80 absorb (290 total)
    grant_talent(&mut f.world, f.hero, 6); // L25L: +2 charges
    reset_cd_and_fill(&mut f);
    f.step(2);

    f.cast(0, w_slot, Target::Unit(wire_id(f.hero)));
    f.step(12);
    f.world.hits.push_back(Hit::spell(
        Some(f.foe),
        None,
        f.hero,
        290,
        DamageKind::Pure,
        rules::NOMINAL_BP,
    ));
    // The 290 absorbed explodes, and the Shard reflects 75 % of it (217.5) as its own blow: through
    // Pudge's 27 %, 211.7 and 158.775, reported 212 and 159.
    let mut shard = taken_by(&step_damage(&mut f, 2), f.foe);
    shard.sort_unstable();
    assert_eq!(shard, [159, 212], "Shard + L20R Aphotic Shield explosion");
}

#[test]
fn curse_of_avernus_slows_dots_grants_ally_as_and_respects_break() {
    let mut f = abaddon_arena(120);
    set_abaddon_skills(&mut f, 25, 0, 0, 4, 0);
    let base_ms = stats_of(&f.world, f.foe).move_speed;
    let base_as = stats_of(&f.world, f.hero).attack_speed;

    // Abaddon attacks enemy: applies Curse debuff + self 1.5x attack speed buff.
    f.world.on_attack_landed_abaddon(f.hero, f.foe);
    f.step(1);
    assert!(
        f.world.has_effect(f.foe, EffectId::CURSE_OF_AVERNUS_DEBUFF),
        "Curse of Avernus must apply debuff on attack"
    );
    assert_eq!(base_ms, Fixed::from_int(280));
    assert_eq!(
        stats_of(&f.world, f.foe).move_speed,
        Fixed::from_int(210),
        "Curse of Avernus must slow enemy by 25%"
    );
    assert!(
        f.world.has_effect(f.hero, EffectId::CURSE_OF_AVERNUS_BUFF),
        "Curse of Avernus must grant attack speed buff to Abaddon"
    );
    assert_eq!(
        stats_of(&f.world, f.hero).attack_speed,
        base_as + Fixed::from_int(45),
        "Abaddon self AS bonus at L4 must be +45"
    );

    // Periodic Magical DoT ticks every 0.5s (15 ticks): damage_per_second 36 at rank 4, 18 a beat
    // through Pudge's 27 %, 13.14, reported 14.
    let beats: Vec<i32> = (0..35)
        .flat_map(|_| f.world.advance_trusted(&[]))
        .filter_map(|event| match event.kind() {
            bota_proto::EventKind::Damaged {
                target,
                amount,
                inflictor: Some(bota_proto::Inflictor::Ability(AbilityId::CURSE_OF_AVERNUS)),
                ..
            } if target == wire_id(f.foe) => Some(amount),
            _ => None,
        })
        .collect();
    assert!(
        !beats.is_empty() && beats.iter().all(|&beat| beat == 14),
        "Curse of Avernus must deal periodic Magical damage: {beats:?}"
    );

    // Allied attacker gets ally AS bonus (+30 at L4).
    let foe_pos = f.pos(f.foe);
    let ally = spawn_creep(
        &mut f.world,
        Team::Radiant,
        foe_pos + Vec2::from_ints(80, 0),
    );
    let ally_base_as = stats_of(&f.world, ally).attack_speed;
    f.world.on_attack_landed_abaddon(ally, f.foe);
    f.step(1);
    assert_eq!(
        stats_of(&f.world, ally).attack_speed,
        ally_base_as + Fixed::from_int(30),
        "Ally attacking cursed target must gain +30 AS"
    );

    // Break prevents applying Curse of Avernus.
    f.world
        .remove_modifiers_where(f.foe, crate::game::RemovalReason::Teardown, |_| true);
    f.world.put_modifier(
        f.hero,
        Modifier::new(ModifierKind::Broken, None, None, Some(120)),
    );
    f.world.refresh_stats();
    f.world.on_attack_landed_abaddon(f.hero, f.foe);
    f.step(1);
    assert!(
        !f.world.has_effect(f.foe, EffectId::CURSE_OF_AVERNUS_DEBUFF),
        "Break must disable Curse of Avernus application"
    );
}

#[test]
fn borrowed_time_active_while_stunned_not_silenced_auto_triggers_heals_and_breaks() {
    let mut f = abaddon_arena(300);
    set_abaddon_skills(&mut f, 20, 0, 0, 0, 3);
    let r_slot = slot_of(&f.world, f.hero, AbilityId::BORROWED_TIME);

    // Active cast refused while silenced.
    f.world.put_modifier(
        f.hero,
        Modifier::new(
            ModifierKind::Control {
                control: bota_core::Control::Silence,
                effect: EffectId::SILENCED,
            },
            Some(f.foe),
            None,
            Some(60),
        ),
    );
    f.world.refresh_stats();
    assert!(
        !f.world
            .begin_ability(f.hero, bota_proto::AbilitySlot(r_slot), Target::None),
        "Borrowed Time must NOT be castable while silenced"
    );
    f.world
        .remove_modifiers_where(f.hero, crate::game::RemovalReason::Teardown, |_| true);

    // Active cast WORKS while stunned, Strong Dispels stun, bypasses Aphotic Shield barrier,
    // and heals for FULL post-mitigation damage (even when damage > current HP) via restoration::heal.
    let w_slot = slot_of(&f.world, f.hero, AbilityId::APHOTIC_SHIELD);
    set_abaddon_skills(&mut f, 20, 0, 4, 0, 3);
    assert!(f.world.begin_ability(
        f.hero,
        bota_proto::AbilitySlot(w_slot),
        Target::Unit(wire_id(f.hero))
    ));
    f.world.put_modifier(
        f.hero,
        Modifier::new(ModifierKind::Stunned, Some(f.foe), None, Some(90)),
    );
    f.world.health.get_mut(f.hero).expect("hp").hp = Fixed::from_int(200);
    f.world.refresh_stats();
    assert!(
        f.world
            .begin_ability(f.hero, bota_proto::AbilitySlot(r_slot), Target::None),
        "Borrowed Time MUST be castable while stunned"
    );
    assert!(
        !f.world.held(f.hero),
        "Borrowed Time must Strong Dispel stun"
    );
    assert!(f.world.has_effect(f.hero, EffectId::BORROWED_TIME));

    // Hit for 500 Pure (> 200 current HP) while Aphotic Shield (210) is active:
    // Aphotic Shield must NOT absorb, and Borrowed Time must heal full 500 (200 -> 700).
    f.world.hits.push_back(Hit::spell(
        Some(f.foe),
        None,
        f.hero,
        500,
        DamageKind::Pure,
        rules::NOMINAL_BP,
    ));
    f.step(1);
    // 200 + 500; Abaddon's own regeneration adds a fraction of an HP in this tick.
    assert_eq!(
        f.hp(f.hero).to_int(),
        700,
        "Borrowed Time must heal full 500 damage even when > current HP"
    );
    assert!(
        f.world.has_effect(f.hero, EffectId::APHOTIC_SHIELD),
        "Aphotic Shield must not absorb damage while Borrowed Time is active"
    );

    // Passive auto-trigger below 400 HP when off cooldown and not broken.
    f.world
        .remove_modifiers_where(f.hero, crate::game::RemovalReason::Teardown, |_| true);
    reset_cd_and_fill(&mut f);
    f.world.health.get_mut(f.hero).expect("hp").hp = Fixed::from_int(450);
    f.world.hits.push_back(Hit::spell(
        Some(f.foe),
        None,
        f.hero,
        100,
        DamageKind::Pure,
        rules::NOMINAL_BP,
    ));
    f.step(1);
    assert!(
        f.world.has_effect(f.hero, EffectId::BORROWED_TIME),
        "Borrowed Time must auto-trigger when damage drops HP below 400"
    );
    assert_eq!(
        f.hp(f.hero).to_int(),
        550,
        "Auto-triggered Borrowed Time must convert the triggering hit to healing"
    );

    // Break prevents passive auto-trigger.
    f.world
        .remove_modifiers_where(f.hero, crate::game::RemovalReason::Teardown, |_| true);
    reset_cd_and_fill(&mut f);
    f.world.put_modifier(
        f.hero,
        Modifier::new(ModifierKind::Broken, Some(f.foe), None, Some(120)),
    );
    f.world.health.get_mut(f.hero).expect("hp").hp = Fixed::from_int(450);
    f.world.refresh_stats();
    f.world.hits.push_back(Hit::spell(
        Some(f.foe),
        None,
        f.hero,
        100,
        DamageKind::Pure,
        rules::NOMINAL_BP,
    ));
    f.step(1);
    assert!(
        !f.world.has_effect(f.hero, EffectId::BORROWED_TIME),
        "Break must prevent Borrowed Time passive auto-trigger"
    );
    assert_eq!(
        f.hp(f.hero).to_int(),
        350,
        "Broken Abaddon must take full damage below 400 HP"
    );
}

#[test]
fn abaddon_teardown_and_determinism() {
    let run = || {
        let mut f = abaddon_arena(350);
        f.world.cheats = true;
        set_abaddon_skills(&mut f, 18, 4, 4, 4, 3);
        let q = slot_of(&f.world, f.hero, AbilityId::MIST_COIL);
        let w = slot_of(&f.world, f.hero, AbilityId::APHOTIC_SHIELD);
        f.cast(0, w, Target::Unit(wire_id(f.hero)));
        f.step(12);
        f.cast(0, q, Target::Unit(wire_id(f.foe)));
        f.step(20);
        let h1 = f.world.hash();
        f.order(
            0,
            Order::Cheat {
                cheat: Cheat::ResetHero,
            },
        );
        f.step(2);
        assert!(
            f.world.abaddon.shields.is_empty(),
            "ResetHero must clear tracked Aphotic Shields"
        );
        h1
    };
    assert_eq!(run(), run(), "Abaddon simulation must be bit-deterministic");
}

#[test]
fn abaddon_projected_view_slot_order_allows_learning_and_casting_borrowed_time() {
    let mut f = abaddon_arena(300);
    f.set_level_and_skills(f.hero, 6, [0, 0, 0, 0, 1]);
    let view = f.world.view(Team::Radiant);
    let me = view
        .units
        .iter()
        .find(|u| u.id == wire_id(f.hero))
        .expect("hero in view");
    let bt_view_idx = me
        .abilities
        .iter()
        .position(|a| a.id == AbilityId::BORROWED_TIME)
        .expect("BORROWED_TIME visible in view") as u8;
    assert_eq!(
        bt_view_idx,
        slot_of(&f.world, f.hero, AbilityId::BORROWED_TIME),
        "Projected view index for BORROWED_TIME must equal AbilityBook slot index"
    );
    f.order(
        0,
        Order::Learn {
            slot: bota_proto::AbilitySlot(bt_view_idx),
        },
    );
    f.step(1);
    assert_eq!(f.world.carried_level(f.hero, AbilityId::BORROWED_TIME), 1);
    f.cast(0, bt_view_idx, Target::None);
    f.step(2);
    assert!(
        f.world.has_effect(f.hero, EffectId::BORROWED_TIME),
        "Casting BORROWED_TIME via projected view index must succeed"
    );
}

#[test]
fn patch_742a_withering_mist_and_curse_talent_scale_from_the_updated_values() {
    let mut f = abaddon_arena(200);
    for (level, cap) in [(1, 36), (10, 45)] {
        set_abaddon_skills(&mut f, level, 0, 0, 1, 0);
        assert_eq!(
            f.world
                .lv_int(f.hero, &WITHERING_MIST_V.max_heal_reduction_pct, 0),
            cap,
        );
    }
    grant_talent(&mut f.world, f.hero, 1);
    assert_eq!(f.world.lv_int(f.hero, &CURSE_OF_AVERNUS_V.curse_dps, 0), 32);
}

#[test]
fn borrowed_time_heals_without_spending_aeon_disk() {
    let mut f = HeroTestFixture::new(HeroId::ABADDON, 400);
    super::hero_harness::give_item(
        &mut f.world,
        f.hero,
        bota_proto::SlotId(0),
        bota_proto::ItemId::AEON_DISK,
    );
    f.world.health.get_mut(f.hero).unwrap().hp = Fixed::from_int(100);
    assert!(f.world.cast_borrowed_time(f.hero, 0));
    let hp = f.hp(f.hero);
    f.world
        .push_hit(Some(f.foe), f.hero, 300, bota_proto::DamageKind::Pure, None);
    f.step(1);
    assert!(!f.wears(f.hero, ModifierKind::ComboBreaker));
    assert!(!f.world.owes_wait(f.hero, bota_proto::ItemId::AEON_DISK));
    assert_eq!(
        f.hp(f.hero).to_int(),
        hp.to_int() + 300,
        "the 300 blow heals 300"
    );
}

/// Borrowed Time turns a blow into healing however big it is: one past what a
/// `Fixed` holds (32,767) heals the body whole, as the release build always did.
#[test]
fn borrowed_time_heals_a_blow_past_what_a_fixed_holds_to_full_health() {
    let mut f = abaddon_arena(300);
    set_abaddon_skills(&mut f, 20, 0, 0, 0, 3);
    let r_slot = slot_of(&f.world, f.hero, AbilityId::BORROWED_TIME);
    assert!(
        f.world
            .begin_ability(f.hero, bota_proto::AbilitySlot(r_slot), Target::None)
    );
    assert!(f.world.has_effect(f.hero, EffectId::BORROWED_TIME));
    f.world.health.get_mut(f.hero).expect("hp").hp = Fixed::from_int(200);
    f.world.hits.push_back(Hit::spell(
        Some(f.foe),
        None,
        f.hero,
        40_000,
        DamageKind::Pure,
        rules::NOMINAL_BP,
    ));
    f.step(1);
    assert!(f.world.alive(f.hero), "Borrowed Time took the blow");
    let max_hp = stats_of(&f.world, f.hero).max_hp;
    assert_eq!(f.hp(f.hero), max_hp, "healed whole, no more");
}

#[test]
fn broken_abaddon_can_still_cast_borrowed_time_manually() {
    let mut f = abaddon_arena(300);
    set_abaddon_skills(&mut f, 6, 0, 0, 0, 1);
    f.world.put_modifier(
        f.hero,
        Modifier::new(ModifierKind::Broken, Some(f.foe), None, Some(120)),
    );
    f.world.refresh_stats();
    assert!(f.world.broken(f.hero));
    let slot = slot_of(&f.world, f.hero, AbilityId::BORROWED_TIME);
    assert!(
        f.world
            .begin_ability(f.hero, bota_proto::AbilitySlot(slot), Target::None)
    );
    assert!(f.world.has_effect(f.hero, EffectId::BORROWED_TIME));
}

#[test]
fn mist_coil_can_target_roshan_as_a_basic_enemy() {
    let mut f = abaddon_arena(800);
    set_abaddon_skills(&mut f, 7, 4, 0, 0, 0);
    let roshan = f.world.spawn_unit(
        &bota_core::ROSHAN,
        Team::Neutral,
        f.mid + Vec2::from_ints(300, 0),
    );
    f.world.settle();
    f.cast_hero_projected(AbilityId::MIST_COIL, Target::Unit(wire_id(roshan)));
    let events: Vec<_> = (0..30).flat_map(|_| f.world.advance_checked(&[])).collect();
    // Roshan is an eligible enemy basic target. His independent spell block
    // can absorb the missile, so admission is witnessed by the committed cast.
    let casts = events
        .iter()
        .filter(|event| {
            matches!(event.kind(),
        bota_proto::EventKind::AbilityCast { caster, ability: AbilityId::MIST_COIL, .. }
        if caster == wire_id(f.hero))
        })
        .count();
    assert_eq!(casts, 1);
}

#[test]
fn mist_coil_heals_an_allied_forged_spirit() {
    let mut f = abaddon_arena(900);
    set_abaddon_skills(&mut f, 3, 1, 0, 0, 0);
    let spirit = f.world.spawn_timed_summon(
        f.hero,
        AbilityId::FORGE_SPIRIT,
        &bota_core::heroes::invoker::FORGED_SPIRIT_UNITS[0][0],
        f.mid + Vec2::from_ints(250, 0),
        300,
        None,
        2,
    );
    f.world.settle();
    f.world.health.get_mut(spirit).unwrap().hp = Fixed::from_int(100);
    f.cast_hero_projected(AbilityId::MIST_COIL, Target::Unit(wire_id(spirit)));
    let events: Vec<_> = (0..30).flat_map(|_| f.world.advance_checked(&[])).collect();
    let heals: Vec<_> = events
        .iter()
        .filter_map(|e| match e.kind() {
            bota_proto::EventKind::Healed {
                target,
                amount,
                inflictor: Some(bota_proto::Inflictor::Ability(AbilityId::MIST_COIL)),
                ..
            } if target == wire_id(spirit) => Some(amount),
            _ => None,
        })
        .collect();
    // Rank-one KV `damage_heal` is 95, and a friendly basic unit receives the heal.
    assert_eq!(heals, [95]);
}

#[test]
fn scepter_mist_coil_heals_an_ally_near_the_primary_target_for_320() {
    let mut f = abaddon_arena(350);
    set_abaddon_skills(&mut f, 7, 4, 0, 0, 0);
    grant_scepter(&mut f.world, f.hero);
    let ally = f.spawn_seated(2, Team::Radiant, HeroId::LION, (350, 150));
    f.world.settle();
    f.world.health.get_mut(ally).unwrap().hp = Fixed::from_int(100);
    f.cast_hero_projected(AbilityId::MIST_COIL, Target::Unit(wire_id(f.foe)));
    let events: Vec<_> = (0..30).flat_map(|_| f.world.advance_checked(&[])).collect();
    let healed: Vec<_> = events
        .iter()
        .filter_map(|e| match e.kind() {
            bota_proto::EventKind::Healed {
                target,
                amount,
                inflictor: Some(bota_proto::Inflictor::Ability(AbilityId::MIST_COIL)),
                ..
            } if target == wire_id(ally) => Some(amount),
            _ => None,
        })
        .collect();
    // Build 6997 KV radius 400 includes the secondary ally. The rank-four 320
    // heal yields 420 HP from 100 before any regeneration.
    assert_eq!(healed, [320]);
}
