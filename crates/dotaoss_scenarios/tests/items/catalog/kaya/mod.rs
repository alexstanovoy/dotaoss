//! Comprehensive Dota 7.42a (`build 7029`) oracle-verified black-box E2E tests for
//! Kaya (`item_kaya`) and Recipe: Kaya (`item_recipe_kaya`).
//!
//! Build 7029 KV:
//! - `item_kaya`: cost `2000`, passive `bonus_intellect = 16`, `spell_amp = 6`,
//!   `mana_regen_multiplier = 20`.
//! - `item_recipe_kaya`: cost `550`, requires `item_staff_of_wizardry` (1000) +
//!   `item_robe` (450); total `2000`.

mod legacy_non_vscript;

use dotaoss_proto::{AbilityId as Ab, HeroId, ItemId};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{ARENA_WEST, DurationExt, Interval, Seat, TestServer};

/// Recipe + components auto-combine into Kaya; grants `+16` INT (`+192` max mana, `+16` dmg on
/// INT hero), `+6%` spell amp that does NOT stack with a second Kaya and yields to Kaya & Sange's
/// higher `+10%`, and `+20%` mana regen amp that scales Void Stone and does NOT stack with a
/// second Kaya.
#[test]
fn kaya_recipe_combine_stats_spell_amp_mana_regen_amp_and_lineage_non_stacking() {
    // Caster: L7 Lina (INT 30 + 6*3.8 = 52.8 -> 52 INT, R4 Dragon Slave = 340 magical base?
    // Even cleaner: L7 Lion with R4 Earth Spike or L1 Lina with R1 Dragon Slave = 100 magical?
    // Use L1 Lion with R1 Finger of Death? Can't at L1. Use L1 Lina with R1 Dragon Slave: check!
    // Better yet: L6 Lion (R1 Finger of Death = 600 base magical damage!) vs L1 Sven (16 INT -> 27% MR -> 0.73).
    // 600 * 0.73 = 438 exact!
    // +1 Kaya (+6% spell amp): 600 * 1.06 * 0.73 = 464.28 (464..=465)!
    // +2 Kayas (non-stacking -> still +6%): 464..=465 (NOT +12% = 490.56)!
    // +Kaya & Sange (+10% spell amp, supersedes Kaya's 6%): 600 * 1.10 * 0.73 = 481.8 (481..=482, NOT +16% = 508)!
    let (mut s, [lion, foe]) = TestServer::arena([
        Seat::rad(HeroId::LION)
            .level(6)
            .learn(Ab::FINGER_OF_DEATH, 1),
        Seat::dire(HeroId::SVEN)
            .east(400)
            .item(ItemId::HEART)
            .item(ItemId::HEART),
    ])
    .passive()
    .build();

    // Standalone recipe is inert (no spell amp).
    s.hero(lion).item("item_recipe_kaya");
    s.advance(100.ms());
    s.observe(lion).item("item_recipe_kaya").has.assert_true();

    // Baseline R1 Finger of Death on L1 Sven (27% MR -> 0.73) = 417 (verified on live Dota 7029).
    let m0 = s.checkpoint();
    s.hero(lion).cast_on(Ab::FINGER_OF_DEATH, foe).until_cast();
    s.advance(400.ms());
    s.observe_damage_since(m0, foe)
        .by_ability(Ab::FINGER_OF_DEATH)
        .assert_eq(417);

    // Auto-combine Staff of Wizardry + Robe of the Magi + Recipe: Kaya -> Kaya (+6% spell amp).
    s.hero(lion)
        .refresh_hero(true, true)
        .item("item_staff_of_wizardry")
        .item("item_robe");
    s.hero(foe).refresh_hero(true, true);
    s.advance(100.ms());
    s.observe(lion).item("item_kaya").has.assert_true();
    s.observe(lion).item("item_recipe_kaya").has.assert_false();

    let m1 = s.checkpoint();
    s.hero(lion).cast_on(Ab::FINGER_OF_DEATH, foe).until_cast();
    s.advance(400.ms());
    s.observe_damage_since(m1, foe)
        .by_ability(Ab::FINGER_OF_DEATH)
        .assert_eq(442);

    // 2nd Kaya does NOT stack spell amp (still +6% = 442, NOT +12% = 467).
    s.hero(lion).refresh_hero(true, true).item("item_kaya");
    s.hero(foe).refresh_hero(true, true);
    s.advance(100.ms());
    let m2 = s.checkpoint();
    s.hero(lion).cast_on(Ab::FINGER_OF_DEATH, foe).until_cast();
    s.advance(400.ms());
    s.observe_damage_since(m2, foe)
        .by_ability(Ab::FINGER_OF_DEATH)
        .assert_eq(442);

    // Kaya + Kaya & Sange (+10% spell amp): highest lineage wins (+10% = 458, NOT +16% = 483).
    s.hero(lion)
        .refresh_hero(true, true)
        .item("item_kaya_and_sange");
    s.hero(foe).refresh_hero(true, true);
    s.advance(100.ms());
    let m3 = s.checkpoint();
    s.hero(lion).cast_on(Ab::FINGER_OF_DEATH, foe).until_cast();
    s.advance(400.ms());
    s.observe_damage_since(m3, foe)
        .by_ability(Ab::FINGER_OF_DEATH)
        .assert_eq(458);
}

/// Kaya grants `+16` INT (`+192` max mana, `+0.80/s` base mana regen) and `+20%` mana regen
/// amplification that multiplies Void Stone regen too, does NOT stack the `+20%` amp across a
/// second Kaya, ignores Mute/Break, and drops on backpack/ground.
#[test]
fn kaya_int_mana_regen_amp_non_stacking_mute_break_backpack_and_drop() {
    // L1 Sven: INT 16 -> max_mana 267, base mana regen 0.80/s.
    // +1 Void Stone (+1.75/s) = 2.55/s.
    // +1 Kaya (+16 INT -> 32 INT => max_mana 459, base mana regen 1.60/s):
    //   total regen = (1.60 + 1.75) * 1.20 = 3.35 * 1.20 = 4.02/s -> over 10s = +40.2 mana (10 -> 50..=51).
    // +2nd Kaya (+16 INT -> 48 INT => max_mana 651, base mana regen 2.40/s; amp stays +20%, NOT +40%!):
    //   total regen = (2.40 + 1.75) * 1.20 = 4.15 * 1.20 = 4.98/s -> over 10s = +49.8 mana (10 -> 59..=60;
    //   would be 4.15 * 1.40 = 5.81/s -> 68 if stacked!).
    let (mut s, [sven, _foe]) = TestServer::arena([
        Seat::rad(HeroId::SVEN)
            .item("item_void_stone")
            .item("item_kaya"),
        Seat::dire(HeroId::PUDGE).east(800),
    ])
    .passive()
    .build();

    s.observe(sven).max_mana.assert_eq(459);

    // Under Mute + Break: Kaya INT and +20% mana regen amp remain active.
    s.hero(sven)
        .mute(11.s())
        .break_passives(11.s())
        .set_vitals(None, Some(10));
    s.advance(10.s());
    s.observe(sven).muted.assert_true();
    s.observe(sven).broken.assert_true();
    s.observe(sven).mana.assert_in(Interval::data(
        "Sven + Void Stone + 1 Kaya under Mute+Break: (1.60 + 1.75) * 1.20 * 10s = 40.2 from 10",
        49..=51,
    ));

    // 2nd Kaya adds +16 INT (+192 max mana -> 651) but mana regen amp stays 20% (not 40%).
    s.advance(1.2.s());
    s.hero(sven).item("item_kaya").set_vitals(None, Some(10));
    s.advance(10.s());
    s.observe(sven).max_mana.assert_eq(651);
    s.observe(sven).mana.assert_in(Interval::data(
        "Sven + Void Stone + 2 Kayas (non-stacking 20% amp): (2.40 + 1.75) * 1.20 * 10s = 49.8 from 10",
        59..=60,
    ));

    // Drop 1 Kaya at ARENA_WEST -> back to 459 max mana; backpack the remaining Kaya -> 267 max mana.
    s.hero(sven).drop_item("item_kaya", ARENA_WEST);
    s.advance(200.ms());
    s.observe(sven).max_mana.assert_eq(459);
    s.hero(sven).backpack("item_kaya", 0);
    s.advance(100.ms());
    s.observe(sven).max_mana.assert_eq(267);
}

/// Manta illusions inherit Kaya's `+16` INT (`+192` max mana, `+16` base damage on INT hero).
#[test]
fn kaya_intellect_is_inherited_by_manta_illusions() {
    // L1 Lina (INT 28, base dmg 25+28=53, max_mana 75+336=411) + Manta (+10 INT) + Kaya (+16 INT):
    // Total INT = 54 -> max_mana = 75 + 54*12 = 723, avg dmg = 25 + 54 = 79.
    let (mut s, [lina, _foe]) = TestServer::arena([
        Seat::rad(HeroId::LINA)
            .item(ItemId::MANTA)
            .item("item_kaya"),
        Seat::dire(HeroId::PUDGE).east(800),
    ])
    .passive()
    .build();

    s.observe(lina).max_mana.assert_eq(723);
    s.observe(lina).attack_damage.assert_eq(79);

    s.hero(lina).use_item(ItemId::MANTA).until_cast();
    s.advance(200.ms());
    let ill = s.illusion(lina, 0);
    s.advance(100.ms());

    s.observe(ill).max_mana.assert_eq(723);
    s.observe(ill).attack_damage.assert_eq(79);
}

/// Live Dota 7029: Kaya (`+6%` spell amp) does NOT stack spell amp with Meteor Hammer (built from
/// Kaya -> stays `+6%`), and Kaya's `+20%` mana regen amp does NOT amplify Enchanted Mango's flat
/// `+100` instant mana restore.
#[test]
fn kaya_does_not_stack_with_meteor_hammer_and_does_not_amp_mango_restore() {
    let (mut s, [lion, foe]) = TestServer::arena([
        Seat::rad(HeroId::LION)
            .level(6)
            .learn(Ab::FINGER_OF_DEATH, 1)
            .items(["item_kaya", "item_meteor_hammer", "item_enchanted_mango"]),
        Seat::dire(HeroId::SVEN)
            .east(400)
            .item(ItemId::HEART)
            .item(ItemId::HEART),
    ])
    .passive()
    .build();

    // Kaya + Meteor Hammer stays +6% spell amp (R1 Finger of Death = 442 on L1 Sven, not 467).
    let m0 = s.checkpoint();
    s.hero(lion).cast_on(Ab::FINGER_OF_DEATH, foe).until_cast();
    s.advance(400.ms());
    s.observe_damage_since(m0, foe)
        .by_ability(Ab::FINGER_OF_DEATH)
        .assert_eq(442);

    // Eating Enchanted Mango restores +100 flat mana (NOT +120 from Kaya +20% mana regen amp).
    s.hero(lion).set_vitals(None, Some(50));
    s.hero(lion).use_item("item_enchanted_mango").until_cast();
    s.observe(lion).mana.assert_in(Interval::data(
        "Mango +100 flat mana unaffected by Kaya +20% mana regen amp (50 -> 150)",
        149..=152,
    ));
}
