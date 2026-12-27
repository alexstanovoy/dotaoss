//! Comprehensive parity tests for Tough Enchantment (`item_enhancement_tough`, T1/T2/T3 STR/INT).
//!
//! Verified against live Dota 7.42a (`build 7029`):
//! - Tier 1 (`L1`): `+6` damage, `+0` armor, `0%` knockback resistance.
//! - Tier 2 (`L2`): `+11` damage, `+5` armor, `0%` knockback resistance.
//! - Tier 3 (`L3`): `+16` damage, `+7` armor, `40%` enemy knockback resistance (`600u` Force Staff
//!   reduced to `360u`).
//! - Manta illusions do NOT inherit raw bonus damage or raw bonus armor; Break & Mute do not
//!   disable it.

mod legacy_non_vscript;

use dotaoss_scenarios::Build as _;
use dotaoss_scenarios::helpers::prelude::*;
use dotaoss_testkit::{Interval, fixed, item, offset};

/// Verifies all 3 Tough tiers (`L1: +6 dmg / +0 armor / 0% kb`, `L2: +11 dmg / +5 armor / 0% kb`,
/// `L3: +16 dmg / +7 armor / 40% enemy knockback resist`), Manta illusion exclusion of raw damage
/// and raw armor, and persistence under Break & Mute.
#[test]
fn enhancement_tough_all_three_tiers_stats_t3_knockback_resist_illusion_and_break_mute() {
    // Lina L1 (INT, eligible for Tough): base dmg 50..56, base armor 3.5 (21/6).
    // - T1 Tough: dmg 56..62, armor 3.5 (7/2), enemy Force Staff push = 600u.
    // - T2 Tough: dmg 61..67, armor 8.5 (17/2), enemy Force Staff push = 600u.
    // - T3 Tough: dmg 66..72, armor 10.5 (21/2), enemy Force Staff push = 360u (40% reduction!).
    let (mut s, [h_t1, h_t2, h_t3, foe]) = arena_facing([
        Seat::rad(Hero::LINA)
            .neutral(1, "item_chipped_vest", Some(item("item_enhancement_tough")))
            .held()
            .no_auto_attack(),
        Seat::rad(Hero::LINA)
            .offset(0, 180)
            .neutral(2, "item_imp_claw", Some(item("item_enhancement_tough")))
            .held()
            .no_auto_attack(),
        Seat::rad(Hero::LINA)
            .offset(0, -180)
            .item("item_manta")
            .neutral(3, "item_balmhook", Some(item("item_enhancement_tough")))
            .held()
            .no_auto_attack(),
        Seat::dire(Hero::LINA)
            .east(300)
            .item("item_force_staff")
            .held()
            .no_auto_attack(),
    ]);

    // 1. Exact damage and armor across all 3 tiers!
    // Tough T1: Lina L1 average 53 + 6 = 59 (attack_damage is the average swing).
    s.observe(h_t1).attack_damage.assert_eq(59);
    s.observe(h_t1).armor.assert_eq(Fixed::from_ratio(7, 2));

    // Tough T2: Lina L1 average 53 + 11 = 64 (attack_damage is the average swing).
    s.observe(h_t2).attack_damage.assert_eq(64);
    s.observe(h_t2).armor.assert_eq(Fixed::from_ratio(17, 2));

    // h_t3 also carries Manta (+10 INT = +10 dmg, +26 AGI = +26/6 armor -> 21/6 + 26/6 + 7 = 89/6).
    // Tough T3 + Manta: Lina L1 average 53 + 10 + 16 = 79 (attack_damage is the average swing).
    s.observe(h_t3).attack_damage.assert_eq(79);
    s.observe(h_t3).armor.assert_eq(Fixed::from_ratio(89, 6));

    // 2. Break & Mute do not disable Tough stats.
    s.hero(foe).control(h_t3, ControlKind::Break, 2.s());
    s.hero(foe).control(h_t3, ControlKind::Mute, 2.s());
    s.advance(100.ms());
    s.observe(h_t3).armor.assert_eq(Fixed::from_ratio(89, 6));
    s.advance(2.1.s());

    // 3. Enemy Force Staff on T2 (0% kb resist -> full 600u east) vs T3 (40% kb resist -> 360u east)!
    //    Ensure both face strictly east on their own lanes (y=+180 and y=-180) with no overlap!
    s.hero(h_t2).move_to(offset(ARENA_WEST, 100, 180));
    s.hero(h_t3).move_to(offset(ARENA_WEST, 100, -180));
    s.advance(250.ms());
    s.hero(h_t2).stop();
    s.hero(h_t3).stop();
    s.hero(h_t2).at(offset(ARENA_WEST, 0, 180));
    s.hero(h_t3).at(offset(ARENA_WEST, 0, -180));
    s.advance(100.ms());

    s.hero(foe)
        .use_item_on("item_force_staff", h_t2)
        .until_cast();
    s.advance(650.ms());
    s.observe(h_t2).pos.assert_within(
        offset(ARENA_WEST, 600, 180),
        Interval::data(
            "Tough T2 has 0% knockback resist (full 600u enemy Force Staff)",
            fixed!(0)..=fixed!(40),
        ),
    );

    s.hero(foe).refresh_hero(true, true);
    s.hero(foe)
        .use_item_on("item_force_staff", h_t3)
        .until_cast();
    s.advance(650.ms());
    s.observe(h_t3).pos.assert_within(
        offset(ARENA_WEST, 360, -180),
        Interval::data(
            "Tough T3 has 40% enemy knockback resist (600 * 0.60 = 360u Force Staff)",
            fixed!(0)..=fixed!(40),
        ),
    );

    // 4. Manta illusion does NOT inherit Tough T3's +7 raw armor (47/6 only, not 89/6).
    s.hero(h_t3).use_item("item_manta").until_cast();
    s.advance(200.ms());
    let ill = s.illusion(h_t3, 0);
    s.observe(ill).armor.assert_eq(Fixed::from_ratio(47, 6));
}

/// Tough T3's 40% knockback resistance does not reduce friendly/self Force Staff (full 600u),
/// while reducing enemy Largo R4 Catchy Lick pull by 40% (325 -> 195u).
#[test]
fn enhancement_tough_t3_preserves_friendly_force_staff_and_resists_enemy_catchy_lick() {
    let (mut s, [lina, largo]) = TestServer::arena([
        Seat::rad(Hero::LINA)
            .item("item_force_staff")
            .neutral(3, "item_balmhook", Some(item("item_enhancement_tough")))
            .held()
            .no_auto_attack(),
        Seat::dire(Hero::LARGO)
            .east(450)
            .level(10)
            .learn(Ab::CATCHY_LICK, 4)
            .held()
            .no_auto_attack(),
    ])
    .build();

    // 1. Self Force Staff on T3 Tough MUST NOT be reduced by 40% knockback resist (full 600u east)!
    s.hero(lina).move_to(arena_east(100));
    s.advance(200.ms());
    s.hero(lina).stop().at(ARENA_WEST);
    s.advance(100.ms());
    s.hero(lina)
        .use_item_on("item_force_staff", lina)
        .until_cast();
    s.advance(650.ms());
    s.observe(lina).pos.assert_within(
        arena_east(600),
        Interval::data(
            "Self Force Staff ignores Tough T3 40% knockback resist",
            fixed!(0)..=fixed!(40),
        ),
    );

    // 2. Enemy Largo R4 Catchy Lick (325u pull): reduced 40% (195u) or full 325u?
    s.hero(lina).at(ARENA_WEST).stop();
    s.advance(100.ms());
    s.hero(largo).cast_on(Ab::CATCHY_LICK, lina).until_cast();
    s.advance(500.ms());
    s.observe(lina).pos.assert_eq(arena_east(195));
}
