//! Comprehensive parity tests for Monkey King Bar (`item_monkey_king_bar` +
//! `item_recipe_monkey_king_bar`).
//!
//! Verified against live Dota 7.42a (`build 7029`):
//! - Cost 5000g = Demon Edge (2200) + Blitz Knuckles (1000) + Quarterstaff (900) + Recipe (900).
//! - Passive `+55` damage, `+50` attack speed.
//! - Pierce (`80%` chance, `apply_effectiveness = 1`): pierces 100% evasion (Windrun), adds `70`
//!   magical damage (`30` on illusions), NOT amplified by Spell Amp (Kaya), pierces BKB Debuff
//!   Immunity taking BKB's `+60%` magic resistance.
//! - Unique pierce (`pierce_unique`): 2x MKB rolls once (single `70` magic proc, not double).
//! - Break & Mute do not disable stats or pierce; purely passive (non-activatable).
//! - Live 7029 reports the `70` magic pierce as part of the attack (`inflictor = nil`, so
//!   `by_item("item_monkey_king_bar") = 0`); `dotaoss` credits it to the item (pinned as
//!   `pv3 RED` below).

mod legacy_non_vscript;

use dotaoss_scenarios::helpers::prelude::*;
use dotaoss_testkit::{Interval, offset};

/// Auto-combining Demon Edge + Blitz Knuckles + Quarterstaff + Recipe creates Monkey King Bar;
/// passive `+55` damage and `+50` AS (backpack & drop remove both); pierces 100% evasion Windrun
/// dealing exact `70` magic pierce damage (`~51`) unaffected by Kaya Spell Amp; under BKB, evasion
/// pierce lands AND magic pierce damage drops by BKB's `+60%` MR (`~20`).
#[test]
fn monkey_king_bar_combine_stats_pierce_evasion_no_spell_amp_and_bkb() {
    // Lina L1 attacker (ranged, dmg 50..56 -> +55 MKB = 105..111).
    // Windranger L1 defender carrying 4x Platemail (+40 armor -> total 43.33 armor, phys factor
    //   1 / (1 + 0.06 * 43.333) = 0.2778; MR 27.25% -> magic factor 0.7275; BKB +60% MR -> 0.291):
    //   - Bare MKB hit: phys (105..111 * 0.2778 = 29..31) + magic (70 * 0.7275 = 50.9) = 80..82!
    //   - MKB + Kaya (+16 INT = +16 dmg -> 121..127, +10% Spell Amp):
    //     phys (121..127 * 0.2778 = 33.6..35.3) + magic (still 50.9, NOT 56.0!) = 84..87!
    //   - MKB + Kaya vs BKB + Windrun:
    //     phys (33.6..35.3) + magic (70 * 0.291 = 20.4) = 54..56!
    let (mut s, [attacker, bare, wr]) = arena_facing([
        Seat::rad(Hero::LINA).held().no_auto_attack(),
        Seat::rad(Hero::LINA).offset(0, 150).held().no_auto_attack(),
        Seat::dire(Hero::WINDRUNNER)
            .east(300)
            .level(1)
            .learn(Ab::WINDRUN, 1)
            .items([
                "item_black_king_bar",
                "item_platemail",
                "item_platemail",
                "item_platemail",
                "item_platemail",
            ])
            .held()
            .no_auto_attack(),
    ]);

    // 1. Auto-combine components -> item_monkey_king_bar (+55 dmg: 50..56 -> 105..111).
    s.hero(attacker)
        .item("item_demon_edge")
        .item("item_blitz_knuckles")
        .item("item_quarterstaff")
        .item("item_recipe_monkey_king_bar");
    s.advance(100.ms());
    s.observe(attacker)
        .item("item_monkey_king_bar")
        .has
        .assert_true();
    s.observe(attacker)
        .item("item_recipe_monkey_king_bar")
        .has
        .assert_false();
    // Lina L1 average (21..29 + 28 INT = 53) + MKB 55 = 108 (attack_damage is the average swing).
    s.observe(attacker).attack_damage.assert_eq(108);

    // 2. Windrun 100% evasion: bare Lina deals 0 damage over 2.2s; MKB Lina pierces Windrun on
    //    first landed hit (`wait_for_damage_on` ignores misses), dealing ~30 phys + 51 magic = 80..83.
    s.hero(wr).cast(Ab::WINDRUN).until_effect(wr, Ef::WINDRUN);
    let m_bare = s.checkpoint();
    s.hero(bare).attack(wr);
    s.advance(2.2.s());
    s.hero(bare).stop();
    s.observe_damage_since(m_bare, wr).total().assert_eq(0);

    s.hero(wr).refresh_hero(true, true);
    s.hero(wr).cast(Ab::WINDRUN).until_cast();
    let m_mkb = s.checkpoint();
    s.hero(attacker).attack(wr);
    s.wait_for_damage_on(attacker, wr, 5.s());
    s.hero(attacker).stop();
    s.advance(150.ms());
    s.observe_damage_since(m_mkb, wr)
        .total()
        .assert_in(Interval::data(
            "MKB pierce vs 43.3-armor WR: ~30 phys + 50.9 magic = 79..83",
            79..=84,
        ));

    // 3. Equip Kaya (+16 dmg, +10% Spell Amp): phys rises +4.5 -> ~34.5, magic stays 50.9 (NOT 56!) -> 83..88.
    s.hero(attacker).item("item_kaya");
    s.hero(wr).refresh_hero(true, true);
    s.hero(wr).cast(Ab::WINDRUN).until_cast();
    let m_kaya = s.checkpoint();
    s.hero(attacker).attack(wr);
    s.wait_for_damage_on(attacker, wr, 5.s());
    s.hero(attacker).stop();
    s.advance(150.ms());
    s.observe_damage_since(m_kaya, wr)
        .total()
        .assert_in(Interval::data(
            "MKB + Kaya (no spell amp on pierce): ~34.5 phys + 50.9 magic = 83..88",
            83..=88,
        ));

    // 4. BKB + Windrun on defender: evasion still pierced (~34.5 phys), magic drops to 20.4 -> 53..58.
    s.hero(wr).refresh_hero(true, true);
    s.hero(wr).cast(Ab::WINDRUN).until_cast();
    s.hero(wr).use_item("item_black_king_bar").until_cast();
    let m_bkb = s.checkpoint();
    s.hero(attacker).attack(wr);
    s.wait_for_damage_on(attacker, wr, 5.s());
    s.hero(attacker).stop();
    s.advance(150.ms());
    s.observe_damage_since(m_bkb, wr)
        .total()
        .assert_in(Interval::data(
            "MKB + Kaya vs BKB + Windrun: ~34.5 phys + 20.4 magic = 53..58",
            52..=58,
        ));

    // 5. Backpack (>5s + 6s mute) and drop remove +55 damage.
    s.hero(attacker).backpack("item_monkey_king_bar", 0);
    s.advance(100.ms());
    // Backpacked MKB: Lina L1 average 53 + Kaya 16 INT = 69 (attack_damage is the average swing).
    s.observe(attacker).attack_damage.assert_eq(69);
    s.advance(5.2.s());
    s.hero(attacker).unbackpack("item_monkey_king_bar", 0);
    s.advance(6.2.s());
    // Unbackpacked MKB: 53 + 16 + 55 = 124 (attack_damage is the average swing).
    s.observe(attacker).attack_damage.assert_eq(124);
    s.hero(attacker)
        .drop_item("item_monkey_king_bar", arena_east(-40));
    s.advance(300.ms());
    // Dropped MKB: 53 + 16 = 69 (attack_damage is the average swing).
    s.observe(attacker).attack_damage.assert_eq(69);
}

/// Break & Mute do not disable MKB; 2x MKB pierces uniquely (single `70` magic proc, not double);
/// Manta illusion procs MKB pierce for `30` magic damage (`~22`) without inheriting `+55` raw
/// damage; purely passive (non-activatable).
#[test]
fn monkey_king_bar_illusion_30_magic_duplicate_unique_break_mute_and_passive() {
    // Windranger L1 with 4x Platemail (43.33 armor -> phys factor 0.2778, MR 27.25% -> magic 0.7275):
    // - Lina + MKB + Manta (115..121 dmg): phys ~33 + 50.9 magic = 82..86.
    // - Lina + 2x MKB + Manta (170..176 dmg): phys ~48 + 50.9 magic = 97..102 (NOT ~150!).
    // - Ranged Manta illusion (28% of 60..66 base = ~17.5 -> * 0.2778 = ~5 phys) + 30*0.7275 = 21.8 magic = 25..29!
    let (mut s, [attacker, wr]) = arena_facing([
        Seat::rad(Hero::LINA)
            .items(["item_monkey_king_bar", "item_manta"])
            .held()
            .no_auto_attack(),
        Seat::dire(Hero::WINDRUNNER)
            .east(300)
            .level(1)
            .learn(Ab::WINDRUN, 1)
            .items([
                "item_platemail",
                "item_platemail",
                "item_platemail",
                "item_platemail",
            ])
            .held()
            .no_auto_attack(),
    ]);

    // 1. Break & Mute do NOT disable MKB pierce or +55 damage (before Manta); purely passive.
    s.hero(wr).control(attacker, ControlKind::Break, 4.s());
    s.hero(wr).control(attacker, ControlKind::Mute, 4.s());
    s.hero(wr).cast(Ab::WINDRUN).until_cast();
    let m_bm = s.checkpoint();
    s.hero(attacker).attack(wr);
    s.wait_for_damage_on(attacker, wr, 5.s());
    s.hero(attacker).stop();
    s.advance(150.ms());
    s.observe_damage_since(m_bm, wr)
        .total()
        .assert_in(Interval::data(
            "MKB pierce under Break+Mute: ~33 phys + 50.9 magic = 81..87",
            81..=87,
        ));
    s.hero(attacker)
        .try_use_item("item_monkey_king_bar")
        .expect_any_rejected();
    s.advance(4.2.s());

    // 2. Duplicate MKB (`2x item_monkey_king_bar`): single unique 70-magic proc (~48 phys + 51 magic = 97..103, not 150!).
    s.hero(attacker).item("item_monkey_king_bar");
    s.hero(wr).refresh_hero(true, true);
    s.hero(wr).cast(Ab::WINDRUN).until_cast();
    let m_dup = s.checkpoint();
    s.hero(attacker).attack(wr);
    s.wait_for_damage_on(attacker, wr, 5.s());
    s.hero(attacker).stop();
    s.advance(150.ms());
    s.observe_damage_since(m_dup, wr)
        .total()
        .assert_in(Interval::data(
            "2x MKB single unique pierce: ~48 phys + 50.9 magic = 96..103 (not double)",
            96..=103,
        ));

    // 3. Manta illusion attacking Windranger under Windrun: deals ~5 phys + 21.8 magic (`bonus_chance_damage_illu = 30`) = 25..29!
    s.hero(attacker)
        .drop_item("item_monkey_king_bar", arena_east(-40));
    s.advance(300.ms());
    s.hero(attacker).use_item("item_manta").until_cast();
    s.advance(200.ms());
    let ill = s.illusion(attacker, 0);
    let ill1 = s.illusion(attacker, 1);
    s.hero(attacker).at(offset(ARENA_WEST, -200, 0));
    s.unit(ill1).at(offset(ARENA_WEST, 0, -300)).stop();
    s.advance(100.ms());
    s.unit(ill).at(offset(ARENA_WEST, 0, 120)).stop();
    s.advance(100.ms());
    s.hero(wr).refresh_hero(true, true);
    s.hero(wr).cast(Ab::WINDRUN).until_cast();
    let m_ill = s.checkpoint();
    s.unit(ill).attack(wr);
    s.wait_for_damage_on(attacker, wr, 5.s());
    s.unit(ill).stop();
    s.advance(150.ms());
    s.observe_damage_since(m_ill, wr)
        .total()
        .assert_in(Interval::data(
            "Manta illusion MKB pierce: ~5 phys + 21.8 magic (30*0.7275) = 24..30",
            24..=30,
        ));
}

/// Live Dota 7029 reports Monkey King Bar's `70` magic pierce as part of the attack itself
/// (`OnEntityHurt` has no inflictor, so `by_item("item_monkey_king_bar") = 0` and `by_attack()`
/// equals the whole hit); `dotaoss` credits the magic pierce to the item (`~51`).
#[test]
#[ignore = "pv3 RED: dotaoss credits MKB's 70 magic pierce to item_monkey_king_bar (SOFT by_item=51) while live 7029 reports it as attack damage with no inflictor (act by_item=0, total 139 vs dotaoss 138)"]
fn monkey_king_bar_pierce_damage_is_reported_as_attack_damage() {
    // Lina L1 (49..57 + 55 MKB = 104..112) vs Windranger L1 (20 AGI -> 3.33 armor, phys factor
    // 1 / 1.2 = 0.8333; MR 27.25% -> 0.7275): phys 86.7..93.3 + magic 70 * 0.7275 = 50.9.
    let (mut s, [attacker, wr]) = arena_facing([
        Seat::rad(Hero::LINA)
            .item("item_monkey_king_bar")
            .held()
            .no_auto_attack(),
        Seat::dire(Hero::WINDRUNNER)
            .east(300)
            .level(1)
            .learn(Ab::WINDRUN, 1)
            .held()
            .no_auto_attack(),
    ]);
    s.hero(wr).cast(Ab::WINDRUN).until_cast();
    let m = s.checkpoint();
    s.hero(attacker).attack(wr);
    s.wait_for_damage_on(attacker, wr, 5.s());
    s.hero(attacker).stop();
    s.advance(150.ms());
    // Control (equal in both engines): the pierced hit's total damage.
    s.observe_damage_since(m, wr)
        .total()
        .assert_in(Interval::data(
            "Pierced MKB hit through Windrun (86.7..93.3 phys + 50.9 magic = 137.6..144.2)",
            137..=145,
        ));
    s.observe_damage_since(m, wr)
        .by_item("item_monkey_king_bar")
        .assert_eq(0);
}
