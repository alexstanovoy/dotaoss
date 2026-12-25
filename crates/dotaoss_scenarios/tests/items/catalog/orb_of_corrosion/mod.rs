//! Comprehensive parity tests for Orb of Corrosion (`item_orb_of_corrosion`).
//!
//! Verified against live Dota 7.42a (`build 7029`):
//! - Cost 880g = Orb of Frost (300) + Blight Stone (300) + 2x Slippers of Agility (280), 0g recipe.
//! - Passive `+7` Agility (`+7/6` armor, `+7` AS, `+7` dmg on AGI heroes).
//! - On-attack debuff (`3.0s`): `-2` armor (applied before attack damage on hit 1), `-8%` slow on
//!   melee / `-16%` slow on ranged, `-18%` heal reduction (`apply_effectiveness`), pierces Debuff
//!   Immunity (BKB), basic dispellable, applied by illusions, ignores Break/Mute, purely passive.
//! - Note: `dotaoss_core::effect` uses `"modifier_item_orb_of_corrosion_debuff"` while live Dota
//!   7029 uses `"modifier_orb_of_corrosion_debuff"`; tests assert armor, MS, and heal amount.

mod dotaoss_only;
mod legacy_non_vscript;

use dotaoss_scenarios::helpers::prelude::*;
use dotaoss_testkit::{Interval, fixed, offset};

/// Auto-combining Orb of Frost + Blight Stone + 2x Slippers creates Orb of Corrosion (`+7 AGI`);
/// applies `-2` armor, `-8%` melee / `-16%` ranged slow, and `-18%` heal reduction over `3.0s`
/// (multi-beat timeline + expiry); pierces BKB Debuff Immunity.
#[test]
fn orb_of_corrosion_combine_stats_armor_slow_anti_heal_duration_and_bkb() {
    // Lina L1 (ranged, AGI 21 -> 3.5 armor, MS 290): with Orb of Corrosion (+7 AGI -> 28/6 armor).
    // Pudge L1 (melee, armor 2.333, MS 280): -8% = 257.6, armor 14/6 - 2 = 2/6.
    // Lina L1 defender (ranged, armor 3.5, MS 290): -16% = 243.6, armor 3.5 - 2 = 1.5.
    let (mut s, [m_atk, r_atk, m_tgt, r_tgt, omni]) = arena_facing([
        Seat::rad(Hero::PUDGE).held().no_auto_attack(),
        Seat::rad(Hero::LINA)
            .offset(0, 160)
            .item("item_orb_of_corrosion")
            .held()
            .no_auto_attack(),
        Seat::dire(Hero::PUDGE)
            .east(120)
            .item("item_black_king_bar")
            .hp(2000)
            .held()
            .no_auto_attack(),
        Seat::dire(Hero::LINA)
            .offset(120, 160)
            .hp(2000)
            .held()
            .no_auto_attack(),
        Seat::dire(Hero::OMNIKNIGHT)
            .offset(240, 160)
            .level(1)
            .learn(Ab::PURIFICATION, 1)
            .held()
            .no_auto_attack(),
    ]);

    // 1. Auto-combine components on Pudge (base armor 13/6 + 7/6 = 20/6 = 3.3333).
    s.hero(m_atk)
        .item("item_orb_of_frost")
        .item("item_blight_stone")
        .item("item_slippers")
        .item("item_slippers");
    s.advance(100.ms());
    s.observe(m_atk)
        .item("item_orb_of_corrosion")
        .has
        .assert_true();
    s.observe(m_atk).armor.assert_eq(Fixed::from_ratio(20, 6));

    // 2. Melee attacker -> Ranged target (`r_tgt`, armor 3.5 -> 1.5, MS 290 -> 243.6).
    //    Move r_atk out of (0, 160) before moving m_atk into (0, 160) to avoid overlap!
    s.hero(r_atk).at(offset(ARENA_WEST, 0, -160));
    s.advance(100.ms());
    s.hero(m_atk).at(offset(ARENA_WEST, 0, 160));
    s.advance(100.ms());
    s.hero(m_atk).attack(r_tgt).until_hit_on(r_tgt);
    s.hero(m_atk).stop();
    s.advance(100.ms());
    s.observe(r_tgt).armor.assert_eq(Fixed::from_ratio(3, 2));
    s.observe(r_tgt).move_speed.assert_in(Interval::data(
        "Orb of Corrosion slows ranged target Lina: 290 * 0.84 = 243.6",
        fixed!(242)..=fixed!(245),
    ));

    // 3. -18% heal reduction: Purification 90 * 0.82 = 73.8 HP (73..=75).
    s.hero(r_tgt).set_vitals(Some(200), None);
    let hp0 = s.observe(r_tgt).hp;
    s.hero(omni).cast_on(Ab::PURIFICATION, r_tgt).until_cast();
    (s.observe(r_tgt).hp - hp0).assert_in(Interval::data(
        "Purification under Orb of Corrosion -18% anti-heal (90 * 0.82 = 73.8)",
        72..=76,
    ));

    // 4. Multi-beat timeline: still active at t=1.5s, expires after 3.0s -> armor 3.5, MS 290.
    s.advance(1.5.s());
    s.observe(r_tgt).armor.assert_eq(Fixed::from_ratio(3, 2));
    s.advance(1.7.s());
    s.observe(r_tgt).armor.assert_eq(Fixed::from_ratio(7, 2));
    s.observe(r_tgt).move_speed.assert_eq(fixed!(290));

    // 5. Ranged attacker -> Melee target (`m_tgt`) WITH BKB active:
    //    Pierces BKB, reduces armor (13/6 - 2 = 1/6) and slows melee target by -8% (257.6)!
    s.hero(m_tgt).use_item("item_black_king_bar").until_cast();
    s.hero(r_atk).attack(m_tgt).until_hit_on(m_tgt);
    s.hero(r_atk).stop();
    s.advance(100.ms());
    s.observe(m_tgt).debuff_immune.assert_true();
    s.observe(m_tgt).armor.assert_eq(Fixed::from_ratio(1, 6));
    s.observe(m_tgt).move_speed.assert_in(Interval::data(
        "Orb of Corrosion pierces BKB & slows melee Pudge: 280 * 0.92 = 257.6",
        fixed!(256)..=fixed!(259),
    ));
}

/// Basic dispel removes Orb of Corrosion; cross-stacking check with Orb of Frost and Blight Stone;
/// Manta illusion inherits `+7 AGI` and applies the debuff; backpack removes `+7 AGI`; Break &
/// Mute do not disable it; purely passive (non-activatable).
#[test]
fn orb_of_corrosion_dispel_stacking_illusion_backpack_break_mute_and_passive() {
    let (mut s, [attacker, foe]) = arena_facing([
        Seat::rad(Hero::LINA)
            .items(["item_orb_of_corrosion", "item_manta"])
            .held()
            .no_auto_attack(),
        Seat::dire(Hero::LINA)
            .east(300)
            .item("item_lotus_orb")
            .hp(2000)
            .held()
            .no_auto_attack(),
    ]);

    // 1. Hit applies -2 armor (Lina 3.5 + Lotus Orb 10 = 13.5 -> 11.5); Lotus Orb basic dispel
    //    removes it immediately.
    s.hero(attacker).attack(foe).until_hit_on(foe);
    s.hero(attacker).stop();
    s.advance(100.ms());
    s.observe(foe).armor.assert_eq(Fixed::from_ratio(23, 2));
    s.hero(foe).use_item_on("item_lotus_orb", foe).until_cast();
    s.advance(100.ms());
    s.observe(foe).armor.assert_eq(Fixed::from_ratio(27, 2));
    s.observe(foe).move_speed.assert_eq(fixed!(290));

    // 2. Break/Mute do not disable; backpack (>5s + 6s mute) removes +7 AGI; purely passive.
    s.hero(foe).control(attacker, ControlKind::Break, 2.s());
    s.hero(foe).control(attacker, ControlKind::Mute, 2.s());
    s.advance(100.ms());
    s.observe(attacker).armor.assert_eq(fixed!(9));
    s.hero(attacker)
        .try_use_item("item_orb_of_corrosion")
        .expect_any_rejected();
    s.advance(2.1.s());
    s.hero(attacker).backpack("item_orb_of_corrosion", 0);
    s.advance(100.ms());
    s.observe(attacker)
        .armor
        .assert_eq(Fixed::from_ratio(47, 6));
    s.advance(5.2.s());
    s.hero(attacker).unbackpack("item_orb_of_corrosion", 0);
    s.advance(6.2.s());
    s.observe(attacker).armor.assert_eq(fixed!(9));

    // 3. Cross-item stacking: Orb of Corrosion + Blight Stone + Orb of Frost on attacker.
    //    Does Orb of Corrosion stack with Blight Stone (-4 vs -2 armor) or Orb of Frost (-29% vs -16%)?
    s.hero(attacker)
        .item("item_blight_stone")
        .item("item_orb_of_frost");
    s.advance(100.ms());
    s.hero(attacker).attack(foe).until_hit_on(foe);
    s.hero(attacker).stop();
    s.advance(100.ms());
    s.observe(foe).armor.assert_eq(Fixed::from_ratio(23, 2));
    s.observe(foe).move_speed.assert_in(Interval::data(
        "Orb of Corrosion does not stack with Orb of Frost (-16% -> 243.6 MS)",
        fixed!(242)..=fixed!(245),
    ));
    s.advance(3.2.s());
    s.observe(foe).armor.assert_eq(Fixed::from_ratio(27, 2));

    // 4. Manta illusion inherits +7 AGI (armor 9.0) AND applies potency-scaled Orb of Corrosion
    //    debuff (`apply_effectiveness = 1`: 35% of -2 = -0.7 -> 13.5 - 0.7 = 12.8 armor)!
    s.hero(attacker)
        .drop_item("item_blight_stone", arena_east(-40));
    s.hero(attacker)
        .drop_item("item_orb_of_frost", arena_east(-80));
    s.advance(300.ms());
    s.hero(attacker).use_item("item_manta").until_cast();
    s.advance(200.ms());
    let ill = s.illusion(attacker, 0);
    let ill1 = s.illusion(attacker, 1);
    // The spot has to be free before the illusion is set down on it.
    s.unit(ill1).at(offset(ARENA_WEST, 0, -300)).stop();
    s.hero(attacker).at(offset(ARENA_WEST, -200, 0));
    s.advance(100.ms());
    s.unit(ill).at(ARENA_WEST).stop();
    s.observe(ill).armor.assert_eq(fixed!(9));
    s.unit(ill).attack(foe).until_hit_on(foe);
    s.unit(ill).stop();
    s.advance(100.ms());
    s.observe(foe).armor.assert_in(Interval::data(
        "Ranged illusion Orb of Corrosion armor debuff (13.5 - 0.7 = 12.8)",
        Fixed::from_ratio(127, 10)..=Fixed::from_ratio(129, 10),
    ));
}

/// Orb of Corrosion hit-1 armor-before-damage order, melee->melee (-8%) vs ranged->ranged (-16%)
/// slow, -18% HP regen reduction, Eye of Skadi slow non-stacking (-40% max wins), and Windrun miss
/// exclusion.
#[test]
fn orb_of_corrosion_hit1_order_same_range_slow_regen_skadi_and_miss() {
    let (mut s, [axe, lina_atk, lina_tgt, pudge_tgt, wr]) = arena_facing([
        Seat::rad(Hero::AXE)
            .item("item_orb_of_corrosion")
            .held()
            .no_auto_attack(),
        Seat::rad(Hero::LINA)
            .offset(0, 180)
            .item("item_orb_of_corrosion")
            .held()
            .no_auto_attack(),
        Seat::dire(Hero::LINA)
            .east(120)
            .items(["item_heart", "item_lifesteal"])
            .held()
            .no_auto_attack(),
        Seat::dire(Hero::PUDGE)
            .offset(120, 320)
            .item("item_heart")
            .held()
            .no_auto_attack(),
        Seat::dire(Hero::WINDRUNNER)
            .offset(0, 320)
            .level(1)
            .learn(Ab::WINDRUN, 1)
            .held()
            .no_auto_attack(),
    ]);

    // 1. Hit-1 damage on Lina (Axe L1 56..60 vs armor 3.5 -> 1.5 before damage -> 51..56,
    //    versus unreduced 3.5 armor -> 46..50).
    let m1 = s.checkpoint();
    s.hero(axe).attack(lina_tgt).until_hit_on(lina_tgt);
    s.hero(axe).stop();
    s.observe_damage_since(m1, lina_tgt)
        .by_attack()
        .assert_in(Interval::data(
            "Hit-1 with -2 armor applied before dmg (56..60 * 0.9174 = 51..56)",
            51..=56,
        ));

    // 2. HP regen reduction: Lina with Heart (clean 2.0s regen = 70..71; -18% debuffed = 57..59).
    s.advance(3.3.s());
    s.set_hp(lina_tgt, 400);
    let hp_clean0 = s.observe(lina_tgt).hp;
    s.advance(2.0.s());
    let clean_regen = s.observe(lina_tgt).hp - hp_clean0;
    clean_regen.assert_in(Interval::data(
        "clean 2s Heart regen on Lina (70..71)",
        69..=72,
    ));

    s.hero(axe).attack(lina_tgt).until_hit_on(lina_tgt);
    s.hero(axe).stop();
    s.set_hp(lina_tgt, 400);
    let hp_cut0 = s.observe(lina_tgt).hp;
    s.advance(2.0.s());
    let cut_regen = s.observe(lina_tgt).hp - hp_cut0;
    cut_regen.assert_in(Interval::data(
        "debuffed 2s Heart regen (-18% -> 57..59)",
        56..=60,
    ));

    // 3. Melee->Melee (-8% on Pudge 280 -> 257.6) and Ranged->Ranged (-16% on Lina 290 -> 243.6).
    s.advance(1.5.s());
    s.hero(axe).at(offset(ARENA_WEST, 200, 320)).hold();
    s.hero(axe).attack(pudge_tgt).until_hit_on(pudge_tgt);
    s.hero(axe).stop();
    s.advance(100.ms());
    s.observe(pudge_tgt).move_speed.assert_in(Interval::data(
        "Melee->Melee Orb of Corrosion slow: 280 * 0.92 = 257.6",
        fixed!(256)..=fixed!(259),
    ));

    s.hero(lina_atk).attack(lina_tgt).until_hit_on(lina_tgt);
    s.hero(lina_atk).stop();
    s.advance(100.ms());
    s.observe(lina_tgt).move_speed.assert_in(Interval::data(
        "Ranged->Ranged Orb of Corrosion slow: 290 * 0.84 = 243.6",
        fixed!(242)..=fixed!(245),
    ));

    // 4. Eye of Skadi (-40% ranged slow) + Orb of Corrosion on Lina: non-stacking max wins (290 * 0.60 = 174).
    s.advance(3.2.s());
    s.hero(lina_atk).item("item_skadi");
    s.advance(100.ms());
    s.hero(lina_atk).attack(lina_tgt).until_hit_on(lina_tgt);
    s.hero(lina_atk).stop();
    s.advance(100.ms());
    s.observe(lina_tgt).move_speed.assert_eq(fixed!(174));

    // 5. Windrun 100% evasion miss does NOT apply Orb of Corrosion (L1 WR armor stays 20/6 = 3.3333).
    s.hero(wr).cast(Ab::WINDRUN).until_cast();
    s.hero(axe).at(offset(ARENA_WEST, -100, 320)).attack(wr);
    s.advance(1.2.s());
    s.hero(axe).stop();
    s.observe(wr).armor.assert_eq(Fixed::from_ratio(20, 6));
}
