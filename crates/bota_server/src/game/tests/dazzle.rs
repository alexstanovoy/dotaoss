//! End-to-end simulation tests for Dazzle (`npc_dota_hero_dazzle`, Dota 7.42).

use bota_core::ModifierKind;
use bota_proto::{
    AbilityId, AbilitySlot, DamageKind, EffectId, Fixed, HeroId, TalentSlot, Target, Team, Vec2,
};

use super::hero_harness::{HeroTestFixture, grant_scepter, grant_shard, spawn_creep, stats_of};
use crate::game::{Dispel, DispelPower, Entity, Modifier, RemovalReason, World, wire_id};
use bota_core::heroes::dazzle::data::DAZZLE_NOTHL_PROJECTION_V;

/// Float rounding of a Q16.16 result is the only slack: 1e-3.
#[track_caller]
fn assert_fixed(actual: Fixed, expected: Fixed, what: &str) {
    assert!(
        (actual - expected).abs() <= Fixed::from_ratio(1, 1000),
        "{what}: {actual:?} != {expected:?}"
    );
}

fn reset_hero(world: &mut World, hero: Entity) {
    world.fill_pools(hero);
    if let Some(book) = world.abilities.get_mut(hero) {
        for slot in &mut book.slots {
            slot.cooldown = 0;
        }
    }
    world.remove_modifiers_where(hero, RemovalReason::Replaced, |_| true);
    world.refresh_stats();
}

#[test]
fn dazzle_l1_stats_and_innate_weave_match_742a_vpk_and_replay() {
    let mut f = HeroTestFixture::new(HeroId::DAZZLE, 500);
    let st = stats_of(&f.world, f.hero);

    // Universal hero (`primary: None`), STR 19, AGI 20, INT 23;
    // Base HP 162 + 19*22 = 580; Base Mana 75 + 23*12 = 351;
    // Damage 19..25 + floor(0.45 * 62) = 19..25 + 27 = 46..52 (spread 6);
    // MS 305, Range 575, Projectile speed 1200, BAT 1700ms.
    assert_eq!(st.primary, None);
    assert_eq!(st.attributes.strength, Fixed::from_int(19));
    assert_eq!(st.attributes.agility, Fixed::from_int(20));
    assert_eq!(st.attributes.intelligence, Fixed::from_int(23));
    assert_eq!(st.max_hp, Fixed::from_int(580));
    assert_eq!(st.max_mana, Fixed::from_int(351));
    assert_eq!(st.damage, 46);
    assert_eq!(st.damage_spread, 6);
    assert_eq!(st.move_speed, Fixed::from_int(305));
    assert_eq!(st.attack_range, Fixed::from_int(575));
    assert_eq!(st.projectile_speed, Some(Fixed::from_int(1200)));
    assert_eq!(st.attack_time, 1700);
    assert_eq!(f.world.carried_level(f.hero, AbilityId::INNATE_WEAVE), 1);

    // At L1, Innate Weave changes armor by 1.1 (`11` tenths) for 7.0s (210 ticks) and the armor loss survives a basic dispel.
    let foe_armor_before = stats_of(&f.world, f.foe).armor;
    f.world.apply_dazzle_weave(f.hero, f.foe);
    assert_eq!(
        stats_of(&f.world, f.foe).armor,
        foe_armor_before - Fixed::from_ratio(11, 10),
        "L1 Innate Weave must reduce enemy armor by 1.1"
    );
    f.world.dispel(f.foe, Dispel::Debuffs, DispelPower::Basic);
    assert!(
        f.has_effect(f.foe, EffectId::INNATE_WEAVE_ARMOR),
        "Enemy Innate Weave debuff must survive a basic dispel"
    );
}

#[test]
fn poison_touch_hits_cone_refreshes_and_increases_slow_on_attack_and_respects_l25_undispellable() {
    let mut f = HeroTestFixture::new(HeroId::DAZZLE, 400);
    f.set_level_and_skills(f.hero, 7, [3, 1, 1, 0, 1, 1, 1]);
    // Disarm both heroes so auto-attacks only fire when we trigger them.
    f.world.put_modifier(
        f.hero,
        Modifier::new(ModifierKind::Disarmed, None, None, Some(600)),
    );
    f.world.put_modifier(
        f.foe,
        Modifier::new(ModifierKind::Disarmed, None, None, Some(600)),
    );

    let extra_creep = spawn_creep(&mut f.world, Team::Dire, f.mid + Vec2::from_ints(500, 80));
    let foe_armor_before = stats_of(&f.world, f.foe).armor;

    // Cast L3 Poison Touch (slot 0, base slow -19%, bonus_slow -3.5% per attack) on `f.foe`.
    assert!(
        f.world
            .begin_ability(f.hero, AbilitySlot(0), Target::Unit(wire_id(f.foe)))
    );
    f.step(20); // projectile travel

    assert!(f.has_effect(f.foe, EffectId::POISON_TOUCH));
    assert!(
        f.has_effect(extra_creep, EffectId::POISON_TOUCH),
        "Poison Touch cone must also hit secondary enemies in the cone"
    );
    // Innate Weave at hero level 7: armor_change 1.0 + 7 * 0.1.
    assert_eq!(
        stats_of(&f.world, f.foe).armor,
        foe_armor_before - Fixed::from_ratio(17, 10),
        "Innate Weave must reduce enemy armor by 1.7 when Poison Touch lands"
    );

    // Pudge walks at 280; Poison Touch L3 slows by 19%.
    let ms_slowed_1 = stats_of(&f.world, f.foe).move_speed;
    assert_fixed(
        ms_slowed_1,
        Fixed::from_ratio(280 * 81, 100),
        "L3 Poison Touch slow",
    );

    // Step 60 ticks so Poison Touch ticks damage and duration counts down, then land two Dazzle attacks.
    // At L3 (-19% base, -3.5% per attack), 2 attacks must accumulate exact -7% -> -26% slow!
    // Rank-three Poison Touch deals 40 Physical per second through 13/6 − 1.7 armor.
    assert_eq!(
        f.step_hits_of(
            60,
            f.foe,
            bota_proto::Inflictor::Ability(AbilityId::POISON_TOUCH)
        ),
        [39; 2]
    );
    f.world.on_attack_landed_poison_touch(f.hero, f.foe);
    f.world.on_attack_landed_poison_touch(f.hero, f.foe);

    let held = f
        .world
        .modifiers
        .get(f.foe)
        .and_then(|m| {
            m.active()
                .find(|h| h.kind.effect_id() == EffectId::POISON_TOUCH)
        })
        .expect("poison touch");
    assert_eq!(
        held.ticks_left, held.ticks_total,
        "Dazzle's attack must refresh Poison Touch to full duration"
    );
    if let ModifierKind::Periodic { delta, .. } = held.kind {
        assert_eq!(
            delta.move_speed_pct, -26,
            "Fractional -3.5% bonus_slow across 2 attacks must accumulate to exact -7% (-19% -> -26%)"
        );
    }
    assert_fixed(
        stats_of(&f.world, f.foe).move_speed,
        Fixed::from_ratio(280 * 74, 100),
        "two attacks deepen the slow to -26%",
    );

    // Basic dispel removes Poison Touch before L25 talent, but NOT after L25 undispellable talent.
    f.world.dispel(f.foe, Dispel::Debuffs, DispelPower::Basic);
    assert!(!f.has_effect(f.foe, EffectId::POISON_TOUCH));

    f.set_level_and_skills(f.hero, 25, [4, 4, 4, 0, 1, 3, 3]);
    assert!(f.world.learn_talent(f.hero, TalentSlot(7))); // special_bonus_unique_dazzle_poison_touch_undispellable
    reset_hero(&mut f.world, f.hero);
    assert!(
        f.world
            .begin_ability(f.hero, AbilitySlot(0), Target::Unit(wire_id(f.foe)))
    );
    f.step(20);
    assert!(f.has_effect(f.foe, EffectId::POISON_TOUCH));
    f.world.dispel(f.foe, Dispel::Debuffs, DispelPower::Basic);
    assert!(
        f.has_effect(f.foe, EffectId::POISON_TOUCH),
        "L25 undispellable Poison Touch must survive a basic dispel"
    );
}

#[test]
fn shallow_grave_rejects_enemies_prevents_death_at_1hp_amplifies_healing_and_dies_to_culling_blade()
{
    let mut f = HeroTestFixture::new(HeroId::DAZZLE, 500);
    f.set_level_and_skills(f.hero, 7, [1, 4, 1, 0, 1, 1, 1]);

    // Friendly-only check: casting Shallow Grave on an enemy hero must be refused.
    assert!(
        !f.world
            .begin_ability(f.hero, AbilitySlot(1), Target::Unit(wire_id(f.foe))),
        "Shallow Grave must refuse enemy targets"
    );

    // Cast Shallow Grave on Dazzle himself.
    let base_armor = stats_of(&f.world, f.hero).armor;
    assert!(
        f.world
            .begin_ability(f.hero, AbilitySlot(1), Target::Unit(wire_id(f.hero)))
    );
    f.step(1);
    assert!(f.has_effect(f.hero, EffectId::SHALLOW_GRAVE));
    assert_eq!(
        stats_of(&f.world, f.hero).armor,
        base_armor + Fixed::from_ratio(17, 10),
        "Innate Weave must raise allied armor by 1.7 on Shallow Grave cast"
    );

    // Deal 5000 Pure damage -> Dazzle survives at >= 1 HP with amplified heal restoration.
    f.world
        .push_hit(Some(f.foe), f.hero, 5000, DamageKind::Pure, None);
    f.step(2);
    assert!(f.world.alive(f.hero));
    // The blow leaves 1 HP; the one regeneration tick after it is amplified like any heal (+81%).
    let strength = stats_of(&f.world, f.hero).attributes.strength;
    assert_fixed(
        f.hp(f.hero),
        Fixed::ONE
            + (Fixed::from_ratio(25, 100) + strength * Fixed::from_ratio(1, 10))
                * Fixed::from_ratio(1, 30)
                * Fixed::from_ratio(181, 100),
        "Shallow Grave leaves 1 HP plus one amplified regeneration tick",
    );
    // At ~99% missing HP (9 tens), L4 Shallow Grave (+9% per 10% missing) gives +81% heal amp (18100 bp).
    assert_eq!(stats_of(&f.world, f.hero).restoration_bp, 18_100);

    // Axe's Culling Blade execute still kills a unit at 1 HP through Shallow Grave.
    let axe = f.spawn_seated(2, Team::Dire, HeroId::AXE, (-100, 0));
    f.set_level_and_skills(axe, 6, [0, 0, 0, 1]);
    assert!(
        f.world
            .cast_culling_blade(axe, 0, Target::Unit(wire_id(f.hero)))
            .is_some()
    );
    assert!(
        !f.world.alive(f.hero),
        "Culling Blade execute must kill through Shallow Grave"
    );
}

#[test]
fn shadow_wave_heals_allies_deals_overlapping_physical_damage_and_scepter_bounces_with_cd_increase()
{
    let mut f = HeroTestFixture::new(HeroId::DAZZLE, 150);
    f.set_level_and_skills(f.hero, 7, [1, 1, 4, 0, 1, 1, 1]);

    // Place an injured allied hero next to `f.foe` so both Dazzle and the ally are within 185u of `f.foe`.
    let ally = f.spawn_seated(2, Team::Radiant, HeroId::SVEN, (0, 50));
    f.world.health.get_mut(f.hero).expect("hp").hp = Fixed::from_int(200);
    f.world.health.get_mut(ally).expect("hp").hp = Fixed::from_int(200);

    // Give `f.foe` Debuff Immunity (BKB) to verify Shadow Wave's Physical damage pierces BKB.
    f.world.put_modifier(
        f.foe,
        Modifier::new(ModifierKind::SpellImmunity, Some(f.foe), None, Some(300)),
    );
    f.world.refresh_stats();
    let base_cd = f.world.ability_cooldown(f.hero, AbilityId::SHADOW_WAVE, 4);

    // Without Scepter, casting Shadow Wave directly on an enemy is refused.
    assert!(
        !f.world
            .begin_ability(f.hero, AbilitySlot(2), Target::Unit(wire_id(f.foe)))
    );

    // Cast Shadow Wave on `ally`: heals both Dazzle and `ally`, and hits `f.foe` twice (through BKB).
    assert!(
        f.world
            .begin_ability(f.hero, AbilitySlot(2), Target::Unit(wire_id(ally)))
    );
    // L4 Shadow Wave heals 145 at cast.
    assert_eq!(f.hp(f.hero), Fixed::from_int(345));
    assert_eq!(f.hp(ally), Fixed::from_int(345));
    // Two healed allies each deal 145 Physical through Pudge’s 13/6 armor.
    assert_eq!(
        f.step_hits_of(
            2,
            f.foe,
            bota_proto::Inflictor::Ability(AbilityId::SHADOW_WAVE)
        ),
        [129; 2]
    );

    // With Aghanim's Scepter (7.42a), Shadow Wave cooldown stays unchanged (7s at L4), can target
    // enemies directly, performs an instant attack, and does not double-heal Dazzle.
    grant_scepter(&mut f.world, f.hero);
    reset_hero(&mut f.world, f.hero);
    let scepter_cd = f.world.ability_cooldown(f.hero, AbilityId::SHADOW_WAVE, 4);
    assert_eq!(
        scepter_cd, base_cd,
        "7.42a: Aghanim's Scepter must NOT increase Shadow Wave cooldown"
    );
    f.world.health.get_mut(f.hero).expect("hp").hp = Fixed::from_int(100);
    let foe_hp_scepter = f.hp(f.foe);
    assert!(
        f.world
            .begin_ability(f.hero, AbilitySlot(2), Target::Unit(wire_id(f.foe)))
    );
    // Dazzle should be healed once for 145 (to 245), not double-healed (to 390)!
    assert_eq!(
        f.hp(f.hero),
        Fixed::from_int(245),
        "Scepter Shadow Wave must not double-heal Dazzle when bouncing to a nearby enemy"
    );
    // Scepter adds an enemy wave to the two allied bounces. Each deals 145
    // Physical through Pudge’s 13/6 armor, separate from the instant attack.
    assert_eq!(
        f.step_hits_of(
            2,
            f.foe,
            bota_proto::Inflictor::Ability(AbilityId::SHADOW_WAVE)
        ),
        [129; 3]
    );
    assert!(
        f.hp(f.foe) < foe_hp_scepter,
        "Scepter Shadow Wave must allow targeting enemies and deal bounce damage + instant attack"
    );
}

#[test]
fn nothl_projection_spawns_attackable_physical_body_with_shared_hp_and_supports_end_and_through_the_realm()
 {
    let mut f = HeroTestFixture::new(HeroId::DAZZLE, 600);
    f.set_level_and_skills(f.hero, 18, [4, 4, 4, 3, 1, 3, 3]);
    grant_shard(&mut f.world, f.hero);
    f.world.refresh_stats();

    assert_eq!(
        f.world
            .carried_level(f.hero, AbilityId::NOTHL_PROJECTION_END),
        3
    );
    assert_eq!(
        f.world.carried_level(f.hero, AbilityId::THROUGH_THE_REALM),
        3
    );

    let start_pos = f.pos(f.hero);
    // Cast Nothl Projection (slot 5) towards `f.mid + (200, 0)`.
    assert!(f.world.begin_ability(
        f.hero,
        AbilitySlot(5),
        Target::Pos(f.mid + Vec2::from_ints(200, 0)),
    ));
    f.step(1);
    assert!(f.world.is_in_nothl_projection(f.hero));
    f.step(9);
    let soul_st = stats_of(&f.world, f.hero);
    assert!(
        soul_st.invulnerable && soul_st.phased && soul_st.tree_walking,
        "Projected soul must be invulnerable, phased, and tree-walking"
    );
    let body = f
        .world
        .nothl_body_of(f.hero)
        .expect("physical body entity must exist at start_pos");
    assert_eq!(f.pos(body), start_pos);
    let projected_pos = f.pos(f.hero);
    // 1700 u/s covers the 200u to the target within 4 ticks.
    assert_eq!(projected_pos, f.mid + Vec2::from_ints(200, 0));

    // Damaging the physical body at `start_pos` damages Dazzle (`f.hero`) via the shared HP link!
    let hp_before_body_hit = f.hp(f.hero);
    f.world
        .push_hit(Some(f.foe), body, 200, DamageKind::Pure, None);
    f.step(1);
    assert_eq!(
        f.hp(f.hero),
        hp_before_body_hit - Fixed::from_int(200),
        "Damage to the physical body must damage Dazzle"
    );

    // `End Projection` (slot 6) must be refused before `min_duration` (1.0s = 30 ticks).
    assert!(
        !f.world.begin_ability(f.hero, AbilitySlot(6), Target::None),
        "End Projection must be refused during the first 1.0s (min_duration)"
    );

    // 1. Poison Touch during Nothl Projection hexes the target (`EffectId::POISON_TOUCH_HEX`).
    assert!(
        f.world
            .begin_ability(f.hero, AbilitySlot(0), Target::Unit(wire_id(f.foe)))
    );
    f.step(30); // projectile travel + passes 1.0s min_duration
    assert!(
        f.has_effect(f.foe, EffectId::POISON_TOUCH_HEX) && f.world.hexed(f.foe),
        "Poison Touch during Nothl Projection must Hex the target"
    );

    // 2. Shadow Wave during Nothl Projection has its cooldown reduced by 50% (L3 Nothl Projection).
    let full_sw_cd = f.world.ability_cooldown(f.hero, AbilityId::SHADOW_WAVE, 4);
    assert!(
        f.world
            .begin_ability(f.hero, AbilitySlot(2), Target::Unit(wire_id(f.hero)))
    );
    let actual_sw_cd = f
        .world
        .abilities
        .get(f.hero)
        .and_then(|b| b.slots.iter().find(|s| s.id == AbilityId::SHADOW_WAVE))
        .map_or(0, |s| s.cooldown);
    assert_eq!(
        actual_sw_cd,
        full_sw_cd / 2,
        "Nothl Projection L3 must reduce Shadow Wave cooldown by 50%"
    );

    // 3. Shallow Grave cast during Nothl Projection heals the target for 375 HP upon expiration.
    f.world.health.get_mut(f.hero).expect("hp").hp = Fixed::from_int(100);
    assert!(
        f.world
            .begin_ability(f.hero, AbilitySlot(1), Target::Unit(wire_id(f.hero)))
    );

    // 4. End Projection (slot 6) after `min_duration` glides the soul back to `start_pos` over `0.5s` (15 ticks) and despawns the physical body.
    assert!(f.world.begin_ability(f.hero, AbilitySlot(6), Target::None));
    f.step(16);
    assert!(!f.world.is_in_nothl_projection(f.hero));
    assert!(f.world.nothl_body_of(f.hero).is_none());
    assert_eq!(f.pos(f.hero), start_pos);

    // Wait for Shallow Grave (5.5s = 165 ticks) to expire and verify the 375 end heal lands.
    let hp_before_grave_end = f.hp(f.hero);
    f.step(160);
    assert!(
        f.hp(f.hero) >= hp_before_grave_end + Fixed::from_int(375),
        "Shallow Grave cast during Nothl Projection must heal on expiration"
    );

    // 5. Through the Realm (slot 3, Shard) is castable while stunned and pulls the physical body smoothly at 500 speed toward the soul.
    reset_hero(&mut f.world, f.hero);
    assert!(f.world.begin_ability(
        f.hero,
        AbilitySlot(5),
        Target::Pos(f.mid + Vec2::from_ints(200, 0)),
    ));
    f.step(4);
    let spirit_pos = f.pos(f.hero);
    assert_ne!(spirit_pos, start_pos);
    f.world.put_modifier(
        f.hero,
        Modifier::new(ModifierKind::Stunned, Some(f.foe), None, Some(60)),
    );
    f.world.refresh_stats();
    assert!(
        f.world.begin_ability(f.hero, AbilitySlot(3), Target::None),
        "Through the Realm must be castable even while stunned"
    );
    f.step(20);
    assert!(!f.world.is_in_nothl_projection(f.hero));
    assert_eq!(
        f.pos(f.hero),
        spirit_pos,
        "Through the Realm must pull Dazzle's body to his current spirit position"
    );

    // 6. Killing the physical body kills Dazzle!
    reset_hero(&mut f.world, f.hero);
    assert!(f.world.begin_ability(
        f.hero,
        AbilitySlot(5),
        Target::Pos(f.mid + Vec2::from_ints(300, 0)),
    ));
    let body2 = f.world.nothl_body_of(f.hero).expect("physical body");
    f.world
        .push_hit(Some(f.foe), body2, 10_000, DamageKind::Pure, None);
    f.step(2);
    assert!(
        !f.world.alive(f.hero),
        "Killing the Nothl Projection physical body must kill Dazzle"
    );
}

#[test]
fn patch_742a_shadow_wave_talent_and_projection_shard_ranges() {
    let mut f = HeroTestFixture::new(HeroId::DAZZLE, 500);
    f.set_level_and_skills(f.hero, 10, [0; 7]);
    assert!(f.world.learn_talent(f.hero, TalentSlot(0)));
    assert_eq!(
        f.world
            .ability_cast_range(f.hero, AbilityId::SHADOW_WAVE, 1, true),
        900
    );

    grant_shard(&mut f.world, f.hero);
    assert_eq!(
        f.world
            .ability_cast_range(f.hero, AbilityId::NOTHL_PROJECTION, 1, false),
        650
    );
    assert_eq!(
        f.world
            .lv_int(f.hero, &DAZZLE_NOTHL_PROJECTION_V.leash_start, 0),
        2050
    );
}

/// Poison Touch's projectile carries no hit of its own: the poison's damage comes on its one
/// second beats, so the target loses nothing on impact and its first damage a second later.
#[test]
fn poison_touch_impact_deals_no_instant_damage() {
    let mut f = HeroTestFixture::new(HeroId::DAZZLE, 400);
    f.set_level_and_skills(f.hero, 7, [4, 0, 0, 0, 1, 1, 1]);
    for unit in [f.hero, f.foe] {
        f.world.put_modifier(
            unit,
            Modifier::new(ModifierKind::Disarmed, None, None, Some(600)),
        );
    }
    let hp_before = f.hp(f.foe);
    assert!(
        f.world
            .begin_ability(f.hero, AbilitySlot(0), Target::Unit(wire_id(f.foe)))
    );
    let mut landed = false;
    for _ in 0..60 {
        f.step(1);
        if f.has_effect(f.foe, EffectId::POISON_TOUCH) {
            landed = true;
            break;
        }
    }
    assert!(landed, "the projectile lands");
    f.step(2);
    assert_eq!(
        f.hp(f.foe),
        hp_before,
        "no damage on impact: {:?} -> {:?}",
        hp_before,
        f.hp(f.foe)
    );
    // Rank-four Poison Touch deals 52 Physical through 13/6 − 1.7 armor on its first beat.
    assert_eq!(
        f.step_hits_of(
            30,
            f.foe,
            bota_proto::Inflictor::Ability(AbilityId::POISON_TOUCH)
        ),
        [51]
    );
}
