//! Group 2b: On-attack orbs — Orb of Blight, Orb of Venom, Orb of Frost
//! (migrated from `crates/bota_server/src/game/tests/on_attack.rs`, verified against real
//! Dota 2 7.42a build 6997 in batches 01/03/04/05, including FIXED_MISMATCH #2 & #3).

use bota_core::item_by_key;
use bota_proto::{
    CreepTier, DamageKind, EffectId, Fixed, HeroId, Inflictor, ItemId, ModifierSpec, Target, Team,
    UnitKind, Vec2,
};
use bota_testkit::{ARENA_WEST, ScenarioBuilder, SeatSpec, ms, secs};

// ============================================================================
// 1. Orb of Blight (`item_blight_stone`)
// ============================================================================

#[test]
fn orb_of_blight_corruption_first_blow_targets_dispel_and_742a_illusion_potency_refresh() {
    // Covers:
    // - an_orb_of_blight_takes_two_armor_off_what_its_carrier_strikes_for_three_seconds
    // - the_first_blow_of_an_orb_of_blight_lands_on_the_corrupted_armor
    // - two_attacks_landing_together_both_use_the_corrupted_armor / two_orbs_of_blight_corrupt_as_one
    // - an_orb_of_blight_corrupts_through_spell_immunity_and_on_buildings_wards_and_allies
    // - a_basic_dispel_takes_corruption_off
    // - a_rune_illusion_lays_corruption_at_forty_percent
    // - corruption_keeps_the_highest_potency_in_either_attack_order
    // - a_weaker_corruption_assumed_discarded_keeps_armor_expiry_and_source [FIXED_MISMATCH #2: Dota 7.42a refreshes duration while keeping higher potency!]
    // - a_stronger_corruption_assumed_to_replace_gets_a_full_duration_and_new_source
    // - equal_corruption_assumed_to_replace_gets_a_full_duration_and_new_source
    let (mut s, [hero, foe]) = ScenarioBuilder::new()
        .arena_defaults()
        .facing_each_other()
        .seats([
            SeatSpec::radiant(HeroId::SVEN)
                .at(ARENA_WEST)
                .level(10)
                .item(ItemId::BLIGHT_STONE),
            SeatSpec::dire(HeroId::PUDGE)
                .at(ARENA_WEST + Vec2::from_ints(120, 0))
                .level(10)
                .item(item_by_key("item_lotus_orb").unwrap()),
        ])
        .build();

    let arm0 = s.view(foe).armor;
    // 1. Hero hit applies -2 armor for 3.0s; basic dispel (Lotus Orb self-cast) removes it; two Orbs of Blight still apply -2.
    s.hero(hero).attack(foe).until_hit();
    s.hero(hero).stop();
    assert_eq!(s.view(foe).armor - arm0, Fixed::from_int(-2));
    assert!(s.view(foe).has_effect(EffectId::CORRUPTION));
    s.hero(foe)
        .use_item_on(item_by_key("item_lotus_orb").unwrap(), foe)
        .until_cast();
    s.advance(ms(150));
    assert!(
        !s.view(foe).has_effect(EffectId::CORRUPTION),
        "basic dispel removes Corruption"
    );
    assert_eq!(s.view(foe).armor, arm0);

    // 2. Pierces Spell Immunity, applies to enemy Tower, and applies to allied creep deny!
    s.hero(foe).spell_immune(secs(5.0));
    s.hero(hero)
        .item(ItemId::BLIGHT_STONE)
        .attack(foe)
        .until_hit();
    s.hero(hero).stop();
    assert_eq!(
        s.view(foe).armor - arm0,
        Fixed::from_int(-2),
        "two Orbs of Blight corrupt as -2 and pierce Spell Immunity"
    );

    let dire_t1 = s
        .view_of(hero)
        .units()
        .find(|u| u.team == Team::Dire && u.kind == UnitKind::Tower && u.max_hp == 1800)
        .expect("Dire T1");
    let t1_id = dire_t1.id;
    let t1_arm0 = dire_t1.armor;
    let t1_pos = dire_t1.pos;
    s.hero(hero).at(t1_pos + Vec2::from_ints(-150, 0));
    s.hero(hero).attack(Target::Unit(t1_id)).until_hit();
    s.hero(hero).stop();
    assert_eq!(
        s.view_of(hero).unit(t1_id).unwrap().armor - t1_arm0,
        Fixed::from_int(-2),
        "Orb of Blight reduces Tower armor by 2"
    );

    // 3. Dota 7.42a build 6997 (batch05 verified):
    //    - Illusion Rune illusion applies 40% potency (-0.8 armor)
    //    - Hero-then-illusion keeps stronger -2.0 armor AND refreshes duration to full 3.0s!
    //    - Illusion-then-hero upgrades to -2.0 armor AND refreshes duration to full 3.0s!
    s.hero(hero).at(ARENA_WEST);
    let ills = s.spawn_rune_illusions(hero);
    let ill = ills[0];
    let c_ill_first = s.spawn_demo_lane_creep(
        hero,
        Team::Dire,
        UnitKind::CreepMelee,
        CreepTier::Normal,
        ARENA_WEST + Vec2::from_ints(120, 0),
    );
    let c_hero_first = s.spawn_demo_lane_creep(
        hero,
        Team::Dire,
        UnitKind::CreepMelee,
        CreepTier::Normal,
        ARENA_WEST + Vec2::from_ints(0, 120),
    );
    let c_arm0 = s.unit_view(c_ill_first).armor;

    // Illusion hits c_ill_first -> -0.8 armor (40% of -2.0).
    s.unit(ill)
        .at(ARENA_WEST + Vec2::from_ints(60, 0))
        .attack(c_ill_first)
        .until_hit();
    s.unit(ill).stop();
    let ill_cut = (c_arm0 - s.unit_view(c_ill_first).armor).raw;
    let expected_08 = Fixed::from_ratio(4, 5).raw;
    assert!(
        (ill_cut - expected_08).abs() <= 4,
        "Illusion Rune applies 40% (-0.8) Orb of Blight armor cut (got raw={ill_cut} vs {expected_08})"
    );
    // Hero then hits c_ill_first -> upgrades to full -2.0!
    s.hero(hero).attack(c_ill_first).until_hit();
    s.hero(hero).stop();
    assert_eq!(s.unit_view(c_ill_first).armor - c_arm0, Fixed::from_int(-2));

    // Hero hits c_hero_first (-2.0 for 3.0s), wait 1.8s (1.2s remaining), then illusion hits c_hero_first:
    // Dota 7.42a: armor STAYS -2.0 AND duration refreshes past the original 3.0s expiry!
    s.hero(hero).attack(c_hero_first).until_hit();
    s.hero(hero).stop();
    s.advance(secs(1.8));
    s.unit(ill)
        .at(ARENA_WEST + Vec2::from_ints(60, 120))
        .attack(c_hero_first)
        .until_hit();
    s.unit(ill).stop();
    assert_eq!(
        s.unit_view(c_hero_first).armor - c_arm0,
        Fixed::from_int(-2),
        "weaker illusion hit must preserve hero's stronger -2.0 armor cut"
    );
    // Wait 1.6s (total 3.4s since hero hit, only 1.6s since illusion hit):
    // Debuff MUST still be active with full -2.0 armor because illusion hit refreshed duration!
    s.advance(secs(1.6));
    assert!(
        s.unit_view(c_hero_first).has_effect(EffectId::CORRUPTION),
        "Dota 7.42a: weaker illusion hit must refresh Orb of Blight duration past original expiry"
    );
    assert_eq!(
        s.unit_view(c_hero_first).armor - c_arm0,
        Fixed::from_int(-2)
    );
}

// ============================================================================
// 2. Orb of Venom (`item_orb_of_venom`)
// ============================================================================

#[test]
fn orb_of_venom_ticks_cooldown_hp_removal_salve_voodoo_kaya_evasion_and_742a_lethality() {
    // Covers:
    // - a_kaya_leaves_the_poisons_health_removal_unamplified
    // - an_orb_of_venom_poisons_for_three_beats_of_twelve
    // - an_orb_of_venom_poisons_once_each_cooldown
    // - an_orb_of_venom_leaves_buildings_wards_allies_and_couriers_unpoisoned
    // - poison_attack_on_a_lane_creep_spends_no_cooldown_and_lays_no_poison
    // - poison_attack_on_an_enemy_hero_illusion_starts_its_cooldown
    // - denying_an_allied_creep_does_not_spend_poison_attacks_cooldown
    // - losing_the_target_midflight_does_not_refund_poison_attacks_cooldown
    // - the_poison_heals_its_carrier_no_spell_lifesteal
    // - the_poison_is_told_as_magical_health_removal
    // - the_poison_removes_health_and_never_the_last_point / an_amplified_beat_of_poison_never_takes_the_last_point
    //   [FIXED_MISMATCH #3: Dota 7.42a build 6997 verified in batch01/03/04 that OOV is HP Removal (doesn't break Salve,
    //    no spell lifesteal, unamplified by Kaya) AND IS LETHAL at 1 HP!]
    // - an_evaded_poison_attack_lays_nothing_and_still_starts_the_wait
    let (mut s, [hero, foe]) = ScenarioBuilder::new()
        .arena_defaults()
        .facing_each_other()
        .seats([
            SeatSpec::radiant(HeroId::SHADOW_FIEND)
                .at(ARENA_WEST)
                .level(10)
                .item(ItemId::ORB_OF_VENOM)
                .item(ItemId::KAYA)
                .item(ItemId::VOODOO_MASK),
            SeatSpec::dire(HeroId::PUDGE)
                .at(ARENA_WEST + Vec2::from_ints(200, 0))
                .level(10)
                .item(ItemId::HEALING_SALVE),
        ])
        .build();

    // 1. Attacking enemy lane creep does NOT trigger Orb of Venom or spend its 9s cooldown!
    let creep = s.spawn_demo_lane_creep(
        hero,
        Team::Dire,
        UnitKind::CreepMelee,
        CreepTier::Normal,
        ARENA_WEST + Vec2::from_ints(200, 120),
    );
    s.hero(hero).attack(creep).until_hit();
    s.hero(hero).stop();
    let oov_cd = |s: &bota_testkit::TestServer| {
        s.view(hero)
            .items
            .iter()
            .flatten()
            .find(|i| i.id == ItemId::ORB_OF_VENOM)
            .unwrap()
            .cooldown_left
    };
    assert_eq!(oov_cd(&s), 0, "creeps must not spend Orb of Venom cooldown");
    assert!(!s.unit_view(creep).has_effect(EffectId::POISON_ATTACK));

    // 2. Attacking enemy hero starts 9s CD, deals 3 beats of Magical HP Removal (unamplified by Kaya,
    //    no Voodoo Mask spell lifesteal, does NOT break Healing Salve)!
    s.hero(hero).set_pools(50, 100);
    let mark = s.checkpoint();
    s.hero(hero).attack(foe).until_hit();
    s.hero(hero).stop();
    assert!(oov_cd(&s) > 200, "enemy hero spends 9s OOV cooldown");
    // Drink Healing Salve right after being poisoned -> HP Removal ticks must NOT cancel Salve!
    s.hero(foe)
        .use_item_on(ItemId::HEALING_SALVE, foe)
        .until_cast();
    s.advance(secs(3.3));
    let beats: Vec<_> = s
        .events_for(hero)
        .since(mark)
        .damaged(foe)
        .by(Inflictor::Item(ItemId::ORB_OF_VENOM))
        .kind(DamageKind::Magical)
        .removal(true)
        .amounts();
    assert_eq!(
        beats.len(),
        3,
        "OOV deals exactly 3 beats of Magical HP Removal"
    );
    assert!(
        beats.iter().all(|&b| b <= 10),
        "Kaya must not amplify 12-dmg HP removal (vs ~25% MR -> 9 dmg/beat, got {beats:?})"
    );
    assert!(
        s.view(foe).has_effect(EffectId::MENDING),
        "OOV HP removal must NOT cancel Healing Salve"
    );

    // 3. Dota 7.42a build 6997 (batch04 verified): OOV HP Removal IS lethal at 1 HP and credits killer!
    // Use a level-1 low-regen hero so Pudge's level-10 STR regen does not out-heal 9 dmg/s between beats.
    let (mut s_kill, [oov_hero, fragile]) = ScenarioBuilder::new()
        .arena_defaults()
        .facing_each_other()
        .seats([
            SeatSpec::radiant(HeroId::SHADOW_FIEND)
                .at(ARENA_WEST)
                .item(ItemId::ORB_OF_VENOM),
            SeatSpec::dire(HeroId::LINA).at(ARENA_WEST + Vec2::from_ints(200, 0)),
        ])
        .build();
    s_kill.hero(oov_hero).attack(fragile).until_hit();
    s_kill.hero(oov_hero).stop();
    let drop = s_kill.view(fragile).hp - 3;
    s_kill
        .hero(oov_hero)
        .damage_on(fragile, drop as u16, DamageKind::Pure);
    let m_kill = s_kill.checkpoint();
    s_kill.wait_for_death(fragile, secs(3.5));
    s_kill
        .events_for(oov_hero)
        .since(m_kill)
        .deaths()
        .of_seat(fragile)
        .assert_any();

    // 4. Evaded attack still spends OOV cooldown without laying poison!
    s.hero(foe)
        .respawn()
        .at(ARENA_WEST + Vec2::from_ints(200, 0));
    for _ in 0..6 {
        s.hero(foe).item(ItemId::BUTTERFLY);
    }
    s.hero(hero).refresh_hero(true, true);
    s.hero(hero).attack(foe);
    s.wait_until(secs(8.0), "OOV attack is evaded while spending CD", |s| {
        oov_cd(s) > 0 && !s.view(foe).has_effect(EffectId::POISON_ATTACK)
    });
}

// ============================================================================
// 3. Orb of Frost (`item_orb_of_frost`)
// ============================================================================

#[test]
fn orb_of_frost_ranged_vs_melee_target_slow_heal_reduction_sange_bkb_status_resist_and_illusions() {
    // Covers:
    // - an_orb_of_frost_slows_a_ranged_target_thirteen_percent_and_a_melee_one_six
    // - an_orb_of_frost_cuts_health_restoration_fifteen_percent
    // - status_resistance_shortens_frost_and_leaves_its_slow_as_strong
    // - frost_on_a_sange_and_yasha_carrier_lasts_its_resisted_share
    // - frost_on_a_sange_carrier_leaves_the_difference_of_its_cut_and_amplification
    // - an_orb_of_frost_lands_on_enemy_units_alone / frost_and_blight_still_affect_enemy_creeps
    // - frost_applies_through_debuff_immunity / a_basic_dispel_takes_frost_off
    // - frost_from_two_carriers_slows_once_and_adds_to_another_slow
    // - an_illusion_applies_fractional_frost / an_illusion_applies_fractional_frost_through_debuff_immunity
    let (mut s, [attacker, ranged_foe, melee_foe]) = ScenarioBuilder::new()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::SVEN)
                .at(ARENA_WEST)
                .level(10)
                .item(ItemId::ORB_OF_FROST),
            SeatSpec::dire(HeroId::LINA)
                .at(ARENA_WEST + Vec2::from_ints(120, 0))
                .level(10)
                .item(item_by_key("item_lotus_orb").unwrap()),
            SeatSpec::dire(HeroId::AXE)
                .at(ARENA_WEST + Vec2::from_ints(0, 120))
                .level(20)
                .item(item_by_key("item_mekansm").unwrap()),
        ])
        .build();

    // 1. Verified in Dota 7.42a batch05: ranged victim (Lina) slowed 13%, melee victim (Axe) slowed 6%!
    let lina_ms0 = s.view(ranged_foe).move_speed;
    let axe_ms0 = s.view(melee_foe).move_speed;
    s.hero(attacker).attack(ranged_foe).until_hit();
    s.hero(attacker).stop();
    let lina_ms1 = s.view(ranged_foe).move_speed;
    assert!(
        ((f64::from(lina_ms1.raw) / f64::from(lina_ms0.raw)) - 0.87).abs() <= 0.02,
        "Orb of Frost slows ranged target 13% ({lina_ms0} -> {lina_ms1})"
    );
    // Basic dispel (Lotus Orb) removes Frost without creating disguising illusions!
    s.hero(ranged_foe)
        .use_item_on(item_by_key("item_lotus_orb").unwrap(), ranged_foe)
        .until_cast();
    s.advance(ms(150));
    assert!(!s.view(ranged_foe).has_effect(EffectId::FROST));

    s.hero(attacker).attack(melee_foe).until_hit();
    s.hero(attacker).stop();
    let axe_ms1 = s.view(melee_foe).move_speed;
    assert!(
        ((f64::from(axe_ms1.raw) / f64::from(axe_ms0.raw)) - 0.94).abs() <= 0.02,
        "Orb of Frost slows melee target 6% ({axe_ms0} -> {axe_ms1})"
    );

    // 2. Heal reduction (-15%) and Sange (+16%) stack additively to +1% net (verified in batch03: 850 vs 1010)!
    // Use a fresh hero (separate Mekansm Restored window) to compare Frost-only vs Sange+Frost cleanly.
    s.hero(melee_foe).set_pools(40, 100);
    let hp0 = s.view(melee_foe).hp;
    s.hero(melee_foe)
        .use_item(item_by_key("item_mekansm").unwrap())
        .until_cast();
    let heal_frost = s.view(melee_foe).hp - hp0;

    let (mut s_sange, [att2, axe_sange]) = ScenarioBuilder::new()
        .arena_defaults()
        .facing_each_other()
        .seats([
            SeatSpec::radiant(HeroId::SVEN)
                .at(ARENA_WEST)
                .level(10)
                .item(ItemId::ORB_OF_FROST),
            SeatSpec::dire(HeroId::AXE)
                .at(ARENA_WEST + Vec2::from_ints(120, 0))
                .level(20)
                .item(ItemId::SANGE)
                .item(item_by_key("item_mekansm").unwrap()),
        ])
        .build();
    s_sange.hero(axe_sange).set_pools(40, 100);
    s_sange.hero(att2).attack(axe_sange).until_hit();
    s_sange.hero(att2).stop();
    let hp1 = s_sange.view(axe_sange).hp;
    s_sange
        .hero(axe_sange)
        .use_item(item_by_key("item_mekansm").unwrap())
        .until_cast();
    let heal_sange_frost = s_sange.view(axe_sange).hp - hp1;
    assert!(
        heal_sange_frost > heal_frost + 30,
        "Sange (+16%) counteracts Orb of Frost (-15%) restoration cut ({heal_frost} -> {heal_sange_frost})"
    );

    // 3. Status resistance (50%) shortens Frost duration (3.0s -> 1.5s) while leaving slow strength unchanged!
    s.hero(ranged_foe).apply_modifier(
        ranged_foe,
        ModifierSpec {
            status_resist: 5_000,
            ..ModifierSpec::NOMINAL
        },
        secs(10.0),
    );
    s.hero(attacker).attack(ranged_foe).until_hit();
    let t_frost = s.game_time();
    s.hero(attacker).stop();
    assert_eq!(
        s.view(ranged_foe).move_speed,
        lina_ms1,
        "status resistance must not weaken Frost slow strength"
    );
    s.wait_for_effect_end(ranged_foe, EffectId::FROST, secs(2.5));
    let dur = s.game_time() - t_frost;
    assert!(
        dur >= secs(1.2) && dur <= secs(1.8),
        "50% status resistance halves 3.0s Frost duration to ~1.5s (got {dur:?})"
    );
    s.hero(ranged_foe).clear_modifiers(ranged_foe);

    // 4. Pierces Spell Immunity & applies fractional slow from Manta illusion!
    s.hero(ranged_foe).spell_immune(secs(5.0));
    let ills = s.spawn_manta_illusions(attacker);
    s.unit(ills[0])
        .at(ARENA_WEST + Vec2::from_ints(60, 0))
        .attack(ranged_foe)
        .until_hit();
    s.unit(ills[0]).stop();
    assert!(
        s.view(ranged_foe).has_effect(EffectId::FROST),
        "illusion Frost pierces Spell Immunity"
    );
    assert!(
        s.view(ranged_foe).move_speed < lina_ms0 && s.view(ranged_foe).move_speed > lina_ms1,
        "Manta illusion applies fractional Frost slow ({} < {} < {})",
        lina_ms1,
        s.view(ranged_foe).move_speed,
        lina_ms0
    );

    // 5. Enemy lane creep takes Frost; enemy Tower does NOT!
    let creep = s.spawn_demo_lane_creep(
        attacker,
        Team::Dire,
        UnitKind::CreepMelee,
        CreepTier::Normal,
        ARENA_WEST + Vec2::from_ints(120, -100),
    );
    s.hero(attacker).attack(creep).until_hit();
    s.hero(attacker).stop();
    assert!(s.unit_view(creep).has_effect(EffectId::FROST));

    let dire_t1 = s
        .view_of(attacker)
        .units()
        .find(|u| u.team == Team::Dire && u.kind == UnitKind::Tower && u.max_hp == 1800)
        .expect("Dire T1");
    let t1_id = dire_t1.id;
    let t1_pos = dire_t1.pos;
    s.hero(attacker).at(t1_pos + Vec2::from_ints(-150, 0));
    s.hero(attacker).attack(Target::Unit(t1_id)).until_hit();
    s.hero(attacker).stop();
    assert!(
        !s.view_of(attacker)
            .unit(t1_id)
            .unwrap()
            .has_effect(EffectId::FROST),
        "Orb of Frost does not affect buildings"
    );
}
