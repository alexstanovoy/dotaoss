//! Comprehensive parity tests for Reaver (`item_reaver`).
//!
//! Verified against live Dota 7.42a (`build 7029`): `+25 STR` (`+500` max HP, `+2.5` HP regen/s,
//! `+25` base damage on STR heroes, `+0` on INT heroes, `+0.45/stat` on Universal heroes),
//! HP-percentage preservation on equip/unequip, duplicate stacking, backpack/drop/break/mute
//! lifecycle, and Manta illusion inheritance.

mod legacy_non_vscript;

use dotaoss_scenarios::helpers::prelude::*;
use dotaoss_testkit::Interval;

/// Build 7029 `item_reaver`: `+25 STR` grants `+500` max HP on all heroes, `+25` attack damage
/// on STR heroes (Pudge L1 `73 -> 98`), `+0` on INT heroes (Lina L1 `53 -> 53`), and
/// `floor((66+25)*0.45) - floor(66*0.45) = 40 - 29 = +11` on Universal heroes (Arc Warden
/// `55 -> 66`). 2x Reaver stacks additively (`+50 STR` -> `+1000` HP, `+50` dmg on Pudge).
#[test]
fn reaver_stats_across_primary_attributes_and_duplicate_stacking() {
    let (mut s, [pudge, lina, aw]) = arena_passive([
        Seat::rad(Hero::PUDGE),
        Seat::rad(Hero::LINA).east(200),
        Seat::dire(Hero::ARC_WARDEN).east(400),
    ]);

    s.observe(pudge).max_hp.assert_eq(700);
    s.observe(pudge).attack_damage.assert_eq(73);
    s.observe(lina).max_hp.assert_eq(620);
    s.observe(lina).attack_damage.assert_eq(53);
    s.observe(aw).max_hp.assert_eq(600);
    s.observe(aw).attack_damage.assert_eq(55);

    s.hero(pudge).item("item_reaver");
    s.hero(lina).item("item_reaver");
    s.hero(aw).item("item_reaver");

    s.observe(pudge).max_hp.assert_eq(1200);
    s.observe(pudge).attack_damage.assert_eq(98);
    s.observe(lina).max_hp.assert_eq(1120);
    s.observe(lina).attack_damage.assert_eq(53);
    s.observe(aw).max_hp.assert_eq(1100);
    s.observe(aw).attack_damage.assert_eq(66);

    s.hero(pudge).item("item_reaver");
    s.observe(pudge).max_hp.assert_eq(1700);
    s.observe(pudge).attack_damage.assert_eq(123);
}

/// `+25 STR` adds `+2.5` HP regen/s (Pudge L1: `5.0/s` bare vs `7.5/s` with Reaver) across a
/// 3-beat regen timeline.
#[test]
fn reaver_hp_regen_timeline() {
    let (mut s, [with_reaver, bare]) = arena_passive([
        Seat::rad(Hero::PUDGE).item("item_reaver"),
        Seat::dire(Hero::PUDGE).east(500),
    ]);
    s.hero(with_reaver).set_vitals(Some(200), None);
    s.hero(bare).set_vitals(Some(200), None);

    // Beat 1 at 4s: bare +20 -> 220, reaver +30 -> 230.
    s.advance(4.s());
    s.observe(bare)
        .hp
        .assert_in(Interval::data("4s bare Pudge regen (5.0/s)", 219..=221));
    s.observe(with_reaver)
        .hp
        .assert_in(Interval::data("4s Reaver Pudge regen (7.5/s)", 229..=231));

    // Beat 2 at 8s: bare +40 -> 240, reaver +60 -> 260.
    s.advance(4.s());
    s.observe(bare)
        .hp
        .assert_in(Interval::data("8s bare Pudge regen (5.0/s)", 239..=241));
    s.observe(with_reaver)
        .hp
        .assert_in(Interval::data("8s Reaver Pudge regen (7.5/s)", 259..=261));

    // Beat 3 at 12s: bare +60 -> 260, reaver +90 -> 290.
    s.advance(4.s());
    s.observe(bare)
        .hp
        .assert_in(Interval::data("12s bare Pudge regen (5.0/s)", 259..=261));
    s.observe(with_reaver)
        .hp
        .assert_in(Interval::data("12s Reaver Pudge regen (7.5/s)", 289..=291));
}

/// Equipping Reaver at 50% HP preserves HP fraction (`350/700 -> 600/1200`), backpacking past
/// 5s grace then unbackpacking enforces the 6s mute CD, drop removes stats immediately, and
/// Break / Mute do not disable passive STR.
#[test]
fn reaver_hp_fraction_backpack_drop_break_and_mute() {
    let (mut s, [pudge, _foe]) = duel(Seat::rad(Hero::PUDGE), sven_at(500));
    s.hero(pudge).set_vitals(Some(350), None);
    s.observe(pudge).max_hp.assert_eq(700);

    s.hero(pudge).item("item_reaver");
    s.observe(pudge).max_hp.assert_eq(1200);
    s.observe(pudge)
        .hp
        .assert_in(Interval::data("50% HP preserved on +500 max HP", 599..=602));

    s.hero(pudge).break_passives(3.s()).mute(3.s());
    s.advance(0.5.s());
    s.observe(pudge).broken.assert_true();
    s.observe(pudge).muted.assert_true();
    s.observe(pudge).max_hp.assert_eq(1200);
    s.observe(pudge).attack_damage.assert_eq(98);
    s.advance(3.s());

    s.hero(pudge).backpack("item_reaver", 0);
    s.advance(0.2.s());
    s.observe(pudge).max_hp.assert_eq(700);
    s.observe(pudge).attack_damage.assert_eq(73);
    s.advance(5.5.s());

    s.hero(pudge).unbackpack("item_reaver", 0);
    s.advance(5.s());
    s.observe(pudge).max_hp.assert_eq(700);
    s.advance(1.5.s());
    s.observe(pudge).max_hp.assert_eq(1200);
    s.observe(pudge).attack_damage.assert_eq(98);

    s.hero(pudge).drop_item("item_reaver", ARENA_WEST);
    s.advance(0.4.s());
    s.observe(pudge).item("item_reaver").has.assert_false();
    s.observe(pudge).max_hp.assert_eq(700);
    s.observe(pudge).attack_damage.assert_eq(73);
}

/// Manta illusions inherit `+25 STR` from Reaver (`+500` max HP and `+25` base attack damage on
/// Pudge).
#[test]
fn reaver_manta_illusion_inherits_strength() {
    let (mut s, [with_reaver, control]) = arena_passive([
        Seat::rad(Hero::PUDGE)
            .item("item_manta")
            .item("item_reaver"),
        Seat::dire(Hero::PUDGE).east(1200).item("item_manta"),
    ]);

    s.hero(with_reaver).use_item("item_manta").until_completed();
    s.hero(control).use_item("item_manta").until_completed();
    s.advance(0.25.s());
    let ill_reaver = s.illusion(with_reaver, 0);
    let ill_ctrl = s.illusion(control, 0);

    // Pudge + Manta: 900 HP, 83 dmg. Plus Reaver (+25 STR): 1400 HP, 108 dmg.
    s.observe(ill_ctrl).max_hp.assert_eq(900);
    s.observe(ill_ctrl).attack_damage.assert_eq(83);
    s.observe(ill_reaver).max_hp.assert_eq(1400);
    s.observe(ill_reaver).attack_damage.assert_eq(108);
}

/// Unequipping Reaver preserves HP fraction (`600/1200 -> 350/700`), respects the 1-HP floor
/// (`1/1200 -> 1/700`, never kills the carrier), and auto-combines with Ring of Tarrasque +
/// Recipe into Heart of Tarrasque.
#[test]
fn reaver_unequip_hp_ratio_one_hp_floor_and_heart_combine() {
    let (mut s, [pudge, _foe]) = duel(Seat::rad(Hero::PUDGE).item("item_reaver"), sven_at(600));
    s.observe(pudge).max_hp.assert_eq(1200);

    // 50% HP unequip via backpack -> 350 / 700 HP!
    s.hero(pudge).set_vitals(Some(600), None);
    s.hero(pudge).backpack("item_reaver", 0);
    s.observe(pudge).max_hp.assert_eq(700);
    s.observe(pudge).hp.assert_in(Interval::data(
        "50% HP preserved on Reaver unequip (350)",
        349..=352,
    ));

    // Re-equip and wait out the 6s backpack mute, drop to 1 HP, drop Reaver -> stays alive >= 1 HP!
    s.hero(pudge).unbackpack("item_reaver", 0);
    s.advance(6.5.s());
    s.observe(pudge).max_hp.assert_eq(1200);
    s.hero(pudge).set_vitals(Some(1), None);
    s.hero(pudge).drop_item("item_reaver", ARENA_WEST);
    s.advance(300.ms());
    s.observe(pudge).alive.assert_true();
    s.observe(pudge).max_hp.assert_eq(700);
    s.observe(pudge).hp.assert_in(Interval::data(
        "1-HP floor on Reaver drop (+0.3s regen)",
        1..=5,
    ));

    // Auto-combine Reaver + Ring of Tarrasque + Recipe -> Heart of Tarrasque!
    s.hero(pudge)
        .item("item_reaver")
        .item("item_ring_of_tarrasque")
        .item("item_recipe_heart");
    s.advance(100.ms());
    s.observe(pudge).item("item_heart").has.assert_true();
    s.observe(pudge).item("item_reaver").has.assert_false();
}
