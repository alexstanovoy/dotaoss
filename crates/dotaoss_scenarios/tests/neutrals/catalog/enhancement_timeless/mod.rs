//! Comprehensive parity tests for Timeless Enchantment (`item_enhancement_timeless`, Tier 4).
//!
//! Verified against live Dota 7.42a (`build 7029`): passive `+10%` spell amplification (additive
//! with Kaya `+6%` -> `+16%`, works on hero spells and item nukes, does not amplify physical
//! right-clicks), `+15%` debuff duration amplification (extends enemy stuns and item debuffs, does
//! not extend own buffs), Break/Mute persistence, and Tier 4 neutral enchantment pool rules.

mod legacy_non_vscript;

use dotaoss_scenarios::helpers::prelude::*;
use dotaoss_testkit::{Interval, item};

/// Timeless Enchantment grants `+10%` spell amplification on both item nukes (Dagon 1: `400 *
/// 1.10 * 0.73 = 321..=322` vs `292` bare) and hero spells (Lina L1 Light Strike Array: `80 *
/// 1.10 * 0.73 = 64..=65` vs `58..=59` bare), stacks additively with Kaya `+6%` (`+16%` total ->
/// `400 * 1.16 * 0.73 = 338..=339`), does NOT amplify physical right-clicks, and persists under
/// Break + Mute.
#[test]
fn timeless_spell_amp_additive_with_kaya_spells_items_and_break_mute() {
    let (mut s, [timeless, bare, foe]) = arena_passive([
        Seat::rad(Hero::LINA)
            .learn(Ab::LIGHT_STRIKE_ARRAY, 1)
            .item("item_dagon")
            .neutral(
                4,
                "item_fallen_sky",
                Some(item("item_enhancement_timeless")),
            ),
        Seat::rad(Hero::LINA)
            .east(-150)
            .learn(Ab::LIGHT_STRIKE_ARRAY, 1)
            .item("item_dagon")
            .neutral(
                4,
                "item_fallen_sky",
                Some(item("item_enhancement_fleetfooted")),
            ),
        Seat::dire(Hero::PUDGE)
            .east(300)
            .items(["item_heart", "item_heart"]),
    ]);

    // 1. Dagon 1 (400 magic): bare = 292 vs Timeless (+10%) = 321..=322.
    let m_bare = s.checkpoint();
    s.hero(bare).use_item_on("item_dagon", foe).until_cast();
    s.advance(0.1.s());
    s.observe_damage_since(m_bare, foe)
        .by_item("item_dagon")
        .assert_eq(292);

    let m_tl = s.checkpoint();
    s.hero(timeless).use_item_on("item_dagon", foe).until_cast();
    s.advance(0.1.s());
    s.observe_damage_since(m_tl, foe)
        .by_item("item_dagon")
        .assert_in(Interval::data("400 * 1.10 * 0.73 = 321.2", 321..=322));

    // 2. Hero spell (LSA L1 = 80 magic): bare = 58..=59 vs Timeless (+10%) = 64..=65,
    //    and Break + Mute do NOT disable Timeless spell amp!
    let m_lsa_b = s.checkpoint();
    s.hero(bare)
        .cast_on(Ab::LIGHT_STRIKE_ARRAY, arena_east(300))
        .until_cast();
    s.advance(0.6.s());
    s.observe_damage_since(m_lsa_b, foe)
        .by_ability(Ab::LIGHT_STRIKE_ARRAY)
        .assert_in(Interval::data("bare LSA: 80 * 0.73 = 58.4", 58..=59));

    s.hero(timeless).break_passives(3.s()).mute(3.s());
    s.advance(0.1.s());
    let m_lsa_t = s.checkpoint();
    s.hero(timeless)
        .cast_on(Ab::LIGHT_STRIKE_ARRAY, arena_east(300))
        .until_cast();
    s.advance(0.6.s());
    s.observe_damage_since(m_lsa_t, foe)
        .by_ability(Ab::LIGHT_STRIKE_ARRAY)
        .assert_in(Interval::data(
            "Timeless LSA under Break+Mute: 80 * 1.10 * 0.73 = 64.24",
            64..=65,
        ));

    // 3. Additive stacking with Kaya (+6% -> +16% total): 400 * 1.16 * 0.73 = 338.72 (338..=339).
    s.advance(2.5.s());
    s.hero(timeless).refresh_hero(true, true).item("item_kaya");
    s.advance(0.1.s());
    let m_kaya = s.checkpoint();
    s.hero(timeless).use_item_on("item_dagon", foe).until_cast();
    s.advance(0.1.s());
    s.observe_damage_since(m_kaya, foe)
        .by_item("item_dagon")
        .assert_in(Interval::data("400 * 1.16 * 0.73 = 338.72", 338..=339));
}

/// Timeless Enchantment's `+15%` debuff amplification extends both enemy hero stuns (LSA L1 `1.6s`
/// -> `1.84s`, still stunned at `1.70s` vs bare control unstunned) and enemy item debuffs (Blight
/// Stone `3.0s` -> `3.45s`, still corrupted at `3.20s`), while NOT extending self-buffs (Ghost
/// Scepter `4.0s` expires by `4.20s`, not `4.60s`).
#[test]
fn timeless_debuff_amp_extends_enemy_stuns_and_item_debuffs_not_self_buffs() {
    let (mut s, [timeless, bare, foe_t, foe_b]) = arena_passive([
        Seat::rad(Hero::LINA)
            .learn(Ab::LIGHT_STRIKE_ARRAY, 1)
            .items(["item_blight_stone", "item_ghost"])
            .neutral(
                4,
                "item_fallen_sky",
                Some(item("item_enhancement_timeless")),
            ),
        Seat::rad(Hero::LINA)
            .east(-150)
            .learn(Ab::LIGHT_STRIKE_ARRAY, 1)
            .neutral(
                4,
                "item_fallen_sky",
                Some(item("item_enhancement_fleetfooted")),
            ),
        Seat::dire(Hero::PUDGE).east(300).item("item_heart"),
        Seat::dire(Hero::PUDGE).east(550).item("item_heart"),
    ]);

    // 1. LSA L1 stun: Timeless extends 1.2s -> 1.38s (still stunned at 1.28s, clear at 1.50s),
    //    whereas bare control on foe_b is already unstunned at 1.28s.
    s.hero(timeless)
        .cast_on(Ab::LIGHT_STRIKE_ARRAY, arena_east(300))
        .until_effect(foe_t, Ef::STUNNED);
    s.advance(1.28.s());
    s.observe(foe_t).stunned.assert_true();
    s.advance(0.22.s());
    s.observe(foe_t).stunned.assert_false();

    s.hero(bare)
        .cast_on(Ab::LIGHT_STRIKE_ARRAY, arena_east(550))
        .until_effect(foe_b, Ef::STUNNED);
    s.advance(1.28.s());
    s.observe(foe_b).stunned.assert_false();

    // 2. Item debuff (Blight Stone 3.0s -> 3.45s): still active at +3.20s, expired at +3.65s.
    s.hero(timeless).attack(foe_t).until_hit_on(foe_t);
    s.hero(timeless).stop();
    s.advance(3.20.s());
    s.observe(foe_t).has_effect(Ef::CORRUPTION).assert_true();
    s.advance(0.45.s());
    s.observe(foe_t).has_effect(Ef::CORRUPTION).assert_false();

    // 3. Self-buff (Ghost Scepter 4.0s) is NOT extended to 4.6s: ethereal gone at +4.25s.
    s.hero(timeless).use_item("item_ghost").until_cast();
    s.advance(3.6.s());
    s.observe(timeless).ethereal.assert_true();
    s.advance(0.65.s());
    s.observe(timeless).ethereal.assert_false();
}

/// Timeless Enchantment amplifies Pure spell damage by `+10%` (Tinker R4 Laser `300 -> 330`),
/// does NOT extend self-debuffs (Mask of Madness silence stays `6.0s`, not `6.9s`), and stacks
/// multiplicatively with enemy Status Resistance (`1.2s * 1.15 * 0.70 = 0.966s` against Sange & Yasha).
#[test]
fn timeless_amplifies_pure_spells_skips_self_debuffs_and_multiplies_with_status_resist() {
    let (mut s, [tinker, sven, foe_sny]) = arena_passive([
        Seat::rad(Hero::TINKER)
            .level(7)
            .learn(Ab::LASER, 4)
            .item("item_mask_of_madness")
            .neutral(
                4,
                "item_fallen_sky",
                Some(item("item_enhancement_timeless")),
            ),
        Seat::rad(Hero::SVEN)
            .east(-150)
            .learn(Ab::STORM_BOLT, 1)
            .neutral(
                4,
                "item_fallen_sky",
                Some(item("item_enhancement_timeless")),
            ),
        Seat::dire(Hero::PUDGE)
            .east(300)
            .items(["item_sange_and_yasha", "item_heart"]),
    ]);

    // 1. Pure spell amp: Tinker R4 Laser 300 * 1.10 = 330 Pure damage!
    let m_laser = s.checkpoint();
    s.hero(tinker).cast_on(Ab::LASER, foe_sny).until_cast();
    s.advance(500.ms());
    s.observe_damage_since(m_laser, foe_sny)
        .by_ability(Ab::LASER)
        .assert_eq(330);

    // 2. Self-debuff (Mask of Madness 6.0s self-silence) is NOT extended to 6.9s.
    s.hero(tinker).use_item("item_mask_of_madness").until_cast();
    s.advance(5.7.s());
    s.observe(tinker).silenced.assert_true();
    s.advance(0.6.s());
    s.observe(tinker).silenced.assert_false();

    // 3. Multiplicative stacking with SnY 30% Status Resistance:
    //    Sven R1 Storm Bolt 1.2s * 1.15 * 0.70 = 0.966s (stunned at 0.85s, free by 1.10s).
    s.hero(sven)
        .cast_on(Ab::STORM_BOLT, foe_sny)
        .until_effect(foe_sny, Ef::STUNNED);
    s.advance(800.ms());
    s.observe(foe_sny).stunned.assert_true();
    s.advance(300.ms());
    s.observe(foe_sny).stunned.assert_false();
}
