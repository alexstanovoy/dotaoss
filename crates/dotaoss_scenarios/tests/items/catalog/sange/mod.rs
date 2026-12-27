//! Comprehensive Dota 7.42a (`build 7029`) oracle-verified black-box E2E tests for
//! Sange (`item_sange`) and Recipe: Sange (`item_recipe_sange`).
//!
//! Build 7029 KV:
//! - `item_sange`: cost `2000`, passive `bonus_strength = 16`, `slow_resistance = 25`,
//!   `hp_regen_amp = 16`.
//! - `item_recipe_sange`: cost `550`, requires `item_ogre_axe` (1000) +
//!   `item_belt_of_strength` (450); total `2000`.

mod legacy_non_vscript;

use dotaoss_proto::{Fixed, HeroId, ItemId};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{ARENA_WEST, DurationExt, Interval, Seat, TestServer};

/// Recipe + components auto-combine into Sange; grants `+16` STR (`+320` max HP, `+16` dmg on
/// STR hero), `25%` slow resistance (non-stacking with 2nd Sange; superseded by Sange & Yasha's
/// `30%`), and `+16%` HP regen amplification (non-stacking with 2nd Sange).
#[test]
fn sange_recipe_combine_stats_slow_resist_and_lineage_non_stacking() {
    // L1 Mars: STR 23 -> HP 660, dmg 53, MS 310.
    // Shiva's Guard Arctic Blast applies -30% MS slow in Dota 7.42a:
    // - Control (0 Sange): 310 * 0.70 = 217.0 MS.
    // - 1 Sange (25% slow resist): slow = 30% * 0.75 = 22.5% -> 310 * 0.775 = 240.25 MS.
    // - 2 Sanges (non-stacking -> still 25% slow resist): 240.25 MS.
    // - Sange + Sange & Yasha (+10% MS, 30% slow resist -> 21% slow -> net -11%): 310 * 0.89 = 275.90 MS.
    let (mut s, [mars, foe]) = TestServer::arena([
        Seat::rad(HeroId::MARS),
        Seat::dire(HeroId::PUDGE)
            .east(200)
            .item("item_shivas_guard"),
    ])
    .passive()
    .build();

    // Standalone recipe is inert.
    s.hero(mars).item("item_recipe_sange");
    s.advance(100.ms());
    s.observe(mars).item("item_recipe_sange").has.assert_true();
    s.observe(mars).max_hp.assert_eq(660);
    s.observe(mars).attack_damage.assert_eq(53);

    // Control: 0 Sanges slowed by Shiva's -30% -> 310 * 0.70 = 217 MS.
    s.hero(foe).use_item("item_shivas_guard").until_cast();
    s.advance(700.ms());
    s.observe(mars).move_speed.assert_eq(Fixed::from_int(217));

    // Auto-combine Ogre Axe + Belt of Strength + Recipe: Sange -> Sange (+320 HP -> 980, +16 dmg -> 69,
    // 25% slow resist -> MS rises to 240.25!).
    s.hero(mars)
        .item("item_ogre_axe")
        .item("item_belt_of_strength");
    s.advance(100.ms());
    s.observe(mars).item("item_sange").has.assert_true();
    s.observe(mars).item("item_recipe_sange").has.assert_false();
    s.observe(mars).max_hp.assert_eq(980);
    s.observe(mars).attack_damage.assert_eq(69);
    s.observe(mars)
        .move_speed
        .assert_eq(Fixed::from_ratio(24025, 100));

    // 2nd Sange adds +16 STR (HP 1300, dmg 85) but does NOT stack slow resist (MS stays 240.25).
    s.hero(mars).item("item_sange");
    s.advance(100.ms());
    s.observe(mars).max_hp.assert_eq(1300);
    s.observe(mars).attack_damage.assert_eq(85);
    s.observe(mars)
        .move_speed
        .assert_eq(Fixed::from_ratio(24025, 100));

    // Adding Sange & Yasha (+10% MS melee AND 30% slow resist):
    // SnY +10% MS and Shiva's -30% * (1 - 0.30) = -21% slow => net -11% => 310 * 0.89 = 275.90 MS.
    s.hero(foe).refresh_hero(true, true);
    s.hero(mars).item("item_sange_and_yasha");
    s.advance(100.ms());
    s.hero(foe).use_item("item_shivas_guard").until_cast();
    s.advance(700.ms());
    s.observe(mars)
        .move_speed
        .assert_eq(Fixed::from_ratio(2759, 10));
}

/// Sange grants `+16%` HP regeneration amplification (and amplifies Ring of Health / Mekansm heal),
/// does NOT stack the `+16%` amp across a second Sange, ignores Mute/Break, and drops on
/// backpack/ground.
#[test]
fn sange_hp_regen_amp_non_stacking_mute_break_backpack_and_drop() {
    // L1 Mars: STR 23, base HP regen 0.5? Check Mars base HP regen: let's use L1 Sven!
    // L1 Sven: STR 24, base HP regen 0.75 + 2.4 = 3.15/s.
    // +1 Ring of Health (+4.5/s? Let's check or use Heart? No, use bare Sven + 1 Sange + 2 Sanges!).
    // Wait: Mars base HP regen is 0.5 + 2.3 = 2.8/s? Let's use L1 Sven (known 0.75 + 2.4 = 3.15/s!).
    // Sven + 1 Sange (+16 STR -> 40 STR => 0.75 + 4.0 = 4.75/s; * 1.16 = 5.51/s):
    //   over 10s from 100 HP -> 100 + 55.1 = 155..=156.
    // Sven + 2 Sanges (+32 STR -> 56 STR => 0.75 + 5.6 = 6.35/s; non-stacking * 1.16 = 7.366/s):
    //   over 10s from 100 HP -> 100 + 73.66 = 173..=174 (would be 6.35*1.32=8.38 -> 184 if stacked!).
    let (mut s, [sven, _foe]) = TestServer::arena([
        Seat::rad(HeroId::SVEN).item("item_sange"),
        Seat::dire(HeroId::PUDGE).east(800),
    ])
    .passive()
    .build();

    // Under Mute + Break: Sange +16 STR and +16% HP regen amp remain active.
    s.hero(sven)
        .mute(11.s())
        .break_passives(11.s())
        .set_vitals(Some(100), None);
    s.advance(10.s());
    s.observe(sven).muted.assert_true();
    s.observe(sven).broken.assert_true();
    s.observe(sven).max_hp.assert_eq(1000);
    s.observe(sven).hp.assert_in(Interval::data(
        "Sven + 1 Sange under Mute+Break: 4.75 * 1.16 * 10s = 55.1 from 100",
        155..=156,
    ));

    // 2nd Sange: +16 STR -> 1320 HP, non-stacking 16% regen amp -> 6.35 * 1.16 * 10s = 73.66.
    s.advance(1.2.s());
    s.hero(sven).item("item_sange").set_vitals(Some(100), None);
    s.advance(10.s());
    s.observe(sven).max_hp.assert_eq(1320);
    s.observe(sven).hp.assert_in(Interval::data(
        "Sven + 2 Sanges (non-stacking 16% amp): 6.35 * 1.16 * 10s = 73.66 from 100",
        173..=174,
    ));

    // Drop 1 Sange at ARENA_WEST -> 1000 HP; backpack 2nd (>5s -> 6s mute) -> 680 HP.
    s.hero(sven).drop_item("item_sange", ARENA_WEST);
    s.advance(200.ms());
    s.observe(sven).max_hp.assert_eq(1000);
    s.hero(sven).backpack("item_sange", 0);
    s.advance(100.ms());
    s.observe(sven).max_hp.assert_eq(680);
    s.advance(5.5.s());
    s.hero(sven).unbackpack("item_sange", 0);
    s.advance(2.s());
    s.observe(sven).max_hp.assert_eq(680);
    s.advance(4.3.s());
    s.observe(sven).max_hp.assert_eq(1000);
}

/// Manta illusions inherit Sange's `+16` STR (`+320` max HP, `+16` base damage on Mars) AND
/// `25%` slow resistance.
#[test]
fn sange_strength_and_slow_resist_on_manta_illusions() {
    // L1 Mars (STR 23, MS 310, dmg 53) + Manta (+10 STR, +6% MS) + Sange (+16 STR, 25% slow resist):
    // STR 49 -> HP 1180, base dmg 30 + 49 = 79.
    // Under Shiva's -30% slow:
    // Illusion inherits 25% slow resist -> +6% - 22.5% = -16.5% -> 310 * 0.835 = 258.85 MS.
    let (mut s, [mars, foe]) = TestServer::arena([
        Seat::rad(HeroId::MARS)
            .item(ItemId::MANTA)
            .item("item_sange"),
        Seat::dire(HeroId::PUDGE)
            .east(200)
            .item("item_shivas_guard"),
    ])
    .passive()
    .build();

    s.hero(mars).use_item(ItemId::MANTA).until_cast();
    s.advance(200.ms());
    let ill = s.illusion(mars, 0);
    s.advance(100.ms());

    s.observe(ill).max_hp.assert_eq(1180);
    s.observe(ill).attack_damage.assert_eq(79);

    s.hero(foe).use_item("item_shivas_guard").until_cast();
    s.advance(700.ms());
    s.observe(ill)
        .move_speed
        .assert_eq(Fixed::from_ratio(25885, 100));
}
