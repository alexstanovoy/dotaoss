//! Comprehensive Dota 7.42a (`build 7029`) parity tests for Quickened neutral enchantment
//! (`item_enhancement_quickened`, Global pool at Tier 1 Lv1 / Tier 2 Lv2 / Tier 3 Lv3).
//!
//! Covers: Tier 1 Lv1 (+14 MS, +0 mana, 0% evasion), Tier 2 Lv2 (+22 MS, +130 mana, 0% evasion),
//! Tier 3 Lv3 (+30 MS, +200 mana, +15% evasion), flat MS stacking with Boots of Speed, Manta
//! illusion inheritance (+30 MS & +200 mana), Break invariance, and non-VScript Global tier
//! pool + Madstone availability checks.

mod legacy_non_vscript;

use dotaoss_proto::HeroId;
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{DurationExt, Interval, Seat, TestServer, item};

use dotaoss_scenarios::helpers::fx;

#[test]
fn enhancement_quickened_all_three_tiers_ms_mana_boots_stack_and_manta_illusions() {
    // L1 Earthshaker (315 MS, 291 max_mana):
    // - T1 Quickened Lv1: +14 MS -> 329 MS, +0 mana -> 291.
    // - T2 Quickened Lv2: +22 MS -> 337 MS, +130 mana -> 421.
    // - T3 Quickened Lv3: +30 MS -> 345 MS, +200 mana -> 491, +15% evasion!
    let (mut s, [lv1, lv2, lv3, _foe]) = TestServer::arena([
        Seat::rad(HeroId::EARTHSHAKER).neutral(
            1,
            "item_possessed_mask",
            Some(item("item_enhancement_quickened")),
        ),
        Seat::rad(HeroId::EARTHSHAKER).offset(0, 150).neutral(
            2,
            "item_spellslinger",
            Some(item("item_enhancement_quickened")),
        ),
        Seat::rad(HeroId::EARTHSHAKER).offset(0, 300).neutral(
            3,
            "item_vile_phial",
            Some(item("item_enhancement_quickened")),
        ),
        Seat::dire(HeroId::LINA).east(1000),
    ])
    .passive()
    .build();

    s.observe(lv1).move_speed.assert_eq(fx(329));
    s.observe(lv1).max_mana.assert_eq(291);

    s.observe(lv2).move_speed.assert_eq(fx(337));
    s.observe(lv2).max_mana.assert_eq(421);

    s.observe(lv3).move_speed.assert_eq(fx(345));
    s.observe(lv3).max_mana.assert_eq(491);

    // Flat MS from Quickened stacks additively with Boots of Speed (+45 -> 390 MS)!
    s.hero(lv3).item("item_boots");
    s.advance(100.ms());
    s.observe(lv3).move_speed.assert_eq(fx(390));

    // Break does NOT disable Quickened MS or max mana!
    s.hero(lv3).break_passives(2.s());
    s.advance(100.ms());
    s.observe(lv3).move_speed.assert_eq(fx(390));
    s.observe(lv3).max_mana.assert_eq(491);

    // Manta illusion inherits +30 MS & +200 mana (ES + Quickened Lv3 + Boots + Manta (+10 INT = +120 mana -> 611)):
    s.hero(lv3).item("item_manta");
    s.advance(100.ms());
    s.observe(lv3).max_mana.assert_eq(611);
    s.hero(lv3).use_item("item_manta").until_cast();
    s.advance(300.ms());
    let ill0 = s.illusion(lv3, 0);
    s.observe(ill0).max_mana.assert_eq(611);
}

#[test]
fn enhancement_quickened_tier3_grants_15_pct_evasion_to_holder_and_illusions() {
    // Live Dota 7029: Tier 3 Quickened (Lv3) grants +15% evasion on both the hero and Manta
    // illusions, whereas Tier 1 (Lv1) and Tier 2 (Lv2) grant 0% evasion.
    let (mut s, [lv2, lv3, _foe]) = TestServer::arena([
        Seat::rad(HeroId::EARTHSHAKER).neutral(
            2,
            "item_spellslinger",
            Some(item("item_enhancement_quickened")),
        ),
        Seat::rad(HeroId::EARTHSHAKER)
            .offset(0, 200)
            .item("item_manta")
            .neutral(
                3,
                "item_vile_phial",
                Some(item("item_enhancement_quickened")),
            ),
        Seat::dire(HeroId::LINA).east(1000),
    ])
    .passive()
    .with_spectator()
    .build();

    assert_eq!(s.view(lv2).evasion, dotaoss_proto::Fixed::ZERO);
    let expected = dotaoss_proto::fixed!(0.15);
    let tol = dotaoss_proto::fixed!(0.002);
    let evasion_bounds = Interval::data(
        "T3 Quickened grants 15% evasion",
        (expected - tol)..=(expected + tol),
    );
    evasion_bounds.assert_contains(s.view(lv3).evasion, "T3 Quickened hero evasion");
    s.hero(lv3).use_item("item_manta").until_cast();
    s.advance(300.ms());
    let ill0 = s.illusion(lv3, 0);
    evasion_bounds.assert_contains(
        s.unit_view(ill0).evasion,
        "T3 Quickened Manta illusion evasion",
    );
}
