//! Comprehensive Dota 7.42a (`build 7029`) parity tests for Nimble neutral enchantment
//! (`item_enhancement_nimble`, Tier 2 Lv1 / Tier 3 Lv2, Agility hero pool).
//!
//! Covers: Tier 2 Lv1 (+6% MS, +12 bonus damage, -2 HP regen), Tier 3 Lv2 (+8% MS, +18 bonus
//! damage, -3 HP regen), negative HP regen floor at 0 (never drains HP below starting HP),
//! Manta illusion inheritance (+8% MS inherited, +18 green damage excluded in combat), Break
//! invariance, and non-VScript Madstone AGI-only Tier 2/3 pool availability checks.

mod legacy_non_vscript;

use dotaoss_proto::{HeroId, ItemId};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{DurationExt, Interval, Seat, TestServer, arena_east, item};

use dotaoss_scenarios::helpers::fx;

#[test]
fn enhancement_nimble_tier2_lv1_and_tier3_lv2_stats_and_zero_regen_floor() {
    // L1 Sniper (AGI, 285 MS, dmg 40..46 avg 43, STR 19 -> base hp_regen = 0.25 + 1.9 = 2.15/s):
    // - Control Sniper (no Nimble): MS 285, dmg 43, 5.0 s regen = ~10.75 HP.
    // - T2 Nimble Lv1 (+6% MS -> 302.1, +12 dmg -> 55, -2 HP regen -> 0.15/s -> 5.0 s = ~0.75 HP).
    // - T3 Nimble Lv2 (+8% MS -> 307.8, +18 dmg -> 61, -3 HP regen -> max(0, 2.15-3) = 0.0/s -> 0 HP, never drains!).
    let (mut s, [ctrl, lv1, lv2, _foe]) = TestServer::arena([
        Seat::rad(HeroId::SNIPER),
        Seat::rad(HeroId::SNIPER).offset(0, 150).neutral(
            2,
            "item_spellslinger",
            Some(item("item_enhancement_nimble")),
        ),
        Seat::rad(HeroId::SNIPER).offset(0, 300).neutral(
            3,
            "item_vile_phial",
            Some(item("item_enhancement_nimble")),
        ),
        Seat::dire(HeroId::LINA).east(1000),
    ])
    .passive()
    .build();

    s.observe(ctrl).move_speed.assert_eq(fx(285));
    s.observe(ctrl).attack_damage.assert_eq(43);

    s.observe(lv1)
        .move_speed
        .assert_in(Interval::data("285 * 1.06 = 302.1", fx(302)..=fx(303)));
    s.observe(lv1).attack_damage.assert_eq(55);

    s.observe(lv2)
        .move_speed
        .assert_in(Interval::data("285 * 1.08 = 307.8", fx(307)..=fx(308)));
    s.observe(lv2).attack_damage.assert_eq(61);

    // Sustained 5.0 s HP regen check: ctrl gains ~11 HP, lv1 gains ~0..1 HP, lv2 gains EXACTLY 0 (never drains)!
    s.hero(ctrl).set_vitals(Some(300), None);
    s.hero(lv1).set_vitals(Some(300), None);
    s.hero(lv2).set_vitals(Some(300), None);
    s.advance(100.ms());
    let h_ctrl0 = s.observe(ctrl).hp;
    let h_lv10 = s.observe(lv1).hp;
    let h_lv20 = s.observe(lv2).hp;
    s.advance(5.0.s());
    (s.observe(ctrl).hp - h_ctrl0)
        .assert_in(Interval::data("control Sniper 2.15/s * 5 = 10.75", 10..=12));
    (s.observe(lv1).hp - h_lv10).assert_in(Interval::data("Nimble Lv1 0.15/s * 5 = 0.75", 0..=2));
    (s.observe(lv2).hp - h_lv20).assert_eq(0);

    // Break does NOT disable Nimble Lv2 MS or damage bonuses!
    s.hero(lv2).break_passives(2.s());
    s.advance(100.ms());
    s.observe(lv2).move_speed.assert_in(Interval::data(
        "Break preserves Nimble Lv2 +8% MS",
        fx(307)..=fx(308),
    ));
    s.observe(lv2).attack_damage.assert_eq(61);
}

#[test]
fn enhancement_nimble_manta_illusion_inherits_ms_not_green_damage() {
    // L1 Sniper + Nimble Lv2 (+8% MS, +18 green dmg) + Manta (+26 AGI -> base dmg 66..72, +6% MS):
    // MS = 285 * (1 + 0.08 + 0.06) = 285 * 1.14 = 324.9!
    // Manta ranged illusion deals 28% of BASE dmg (66..72 -> 18.5..20.2 raw, vs Lina 3.5 armor * 0.8264 -> 15..17),
    // NOT including +18 green damage!
    let (mut s, [sniper, foe]) = TestServer::arena([
        Seat::rad(HeroId::SNIPER).item("item_manta").neutral(
            3,
            "item_vile_phial",
            Some(item("item_enhancement_nimble")),
        ),
        Seat::dire(HeroId::LINA).east(1000).item(ItemId::HEART),
    ])
    .passive()
    .build();

    s.observe(sniper)
        .move_speed
        .assert_in(Interval::data("285 * 1.14 = 324.9", fx(324)..=fx(326)));

    s.hero(sniper).use_item("item_manta").until_cast();
    s.advance(300.ms());
    let ill0 = s.illusion(sniper, 0);
    let ill1 = s.illusion(sniper, 1);
    s.unit(ill1).hold();
    s.observe(ill0).move_speed.assert_in(Interval::data(
        "illusion inherits Nimble +8% + Manta +6% = 324.9",
        fx(324)..=fx(326),
    ));

    // Move ill0 adjacent (150 u -> minimal Keen Scope bonus ~2 dmg) and land 1 hit on ranged Lina!
    s.unit(ill0).at(arena_east(850));
    s.advance(100.ms());
    let m = s.checkpoint();
    s.unit(ill0).attack(foe).until_hit();
    s.unit(ill0).hold();
    s.advance(100.ms());
    // 28% of (66..72) * 0.8264 = 15..17 (+ ~0..2 Keen Scope) -> 14..=19 (would be 20..22 if +18 green applied).
    s.observe_damage_since(m, foe)
        .by_attack()
        .assert_in(Interval::data(
            "ranged illusion 28% base dmg (excludes +18 green)",
            14..=19,
        ));
}
