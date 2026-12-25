//! Comprehensive parity tests for Soul Booster (`item_soul_booster`).
//!
//! Verified against live Dota 7.42a (`build 7029`):
//! - Cost 3000g = Point Booster (1200) + Vitality Booster (1000) + Energy Booster (800), 0g recipe.
//! - Passive `+425` Health and `+425` Mana.

mod legacy_non_vscript;

use dotaoss_scenarios::helpers::prelude::*;
use dotaoss_testkit::Interval;

/// Auto-combining Point Booster + Vitality Booster + Energy Booster produces Soul Booster
/// (`+425` HP, `+425` mana), consuming all three components; multiple copies stack; drop reverts
/// both pools and preserves HP/mana fraction.
#[test]
fn soul_booster_auto_combine_stats_stacking_and_drop() {
    // Lina L1: 620 max HP, 411 max mana.
    let (mut s, [lina, _foe]) = duel(Seat::rad(Hero::LINA), Seat::dire(Hero::AXE).east(600));
    s.observe(lina).max_hp.assert_eq(620);
    s.observe(lina).max_mana.assert_eq(411);

    // Grant the 3 components -> auto-combines into Soul Booster!
    s.hero(lina)
        .item("item_point_booster")
        .item("item_vitality_booster")
        .item("item_energy_booster");
    s.advance(100.ms());
    s.observe(lina).item("item_soul_booster").has.assert_true();
    s.observe(lina)
        .item("item_point_booster")
        .has
        .assert_false();
    s.observe(lina)
        .item("item_vitality_booster")
        .has
        .assert_false();
    s.observe(lina)
        .item("item_energy_booster")
        .has
        .assert_false();
    s.observe(lina).max_hp.assert_eq(1045);
    s.observe(lina).max_mana.assert_eq(836);

    // Injure to 50% pools (522 HP, 418 mana) and equip a second Soul Booster (+850 -> 1470 / 1261).
    s.hero(lina).set_vitals(Some(522), Some(418));
    s.hero(lina).item("item_soul_booster");
    s.advance(100.ms());
    s.observe(lina).max_hp.assert_eq(1470);
    s.observe(lina).max_mana.assert_eq(1261);
    s.observe(lina).hp.assert_in(Interval::data(
        "50% HP preserved on +425 max HP (+0.1s regen)",
        733..=737,
    ));
    s.observe(lina).mana.assert_in(Interval::data(
        "50% mana preserved on +425 max mana (+0.1s regen)",
        629..=632,
    ));

    // Drop one Soul Booster -> back to 1045 HP / 836 mana.
    s.hero(lina).drop_item("item_soul_booster", arena_east(40));
    s.advance(300.ms());
    s.observe(lina).max_hp.assert_eq(1045);
    s.observe(lina).max_mana.assert_eq(836);
}

/// Backpack removes `+425` HP and `+425` mana immediately with 6s mute on return; Manta illusions
/// inherit raw max HP and max mana; Break/Mute do not disable it; non-activatable.
#[test]
fn soul_booster_backpack_illusion_break_mute_and_non_activatable() {
    let (mut s, [am, foe]) = duel(
        Seat::rad(Hero::ANTIMAGE).items(["item_soul_booster", "item_manta"]),
        Seat::dire(Hero::LINA).east(600),
    );
    // AM L1 (620 HP, 219 mana) + Manta (+200 HP, +120 mana) + Soul Booster (+425 HP, +425 mana):
    // = 1245 max HP, 764 max mana.
    s.observe(am).max_hp.assert_eq(1245);
    s.observe(am).max_mana.assert_eq(764);

    // Break + Mute do not disable passive Soul Booster stats.
    s.hero(foe).control(am, ControlKind::Break, 1.5.s());
    s.hero(foe).control(am, ControlKind::Mute, 1.5.s());
    s.advance(100.ms());
    s.observe(am).max_hp.assert_eq(1245);
    s.observe(am).max_mana.assert_eq(764);
    s.advance(1.6.s());

    // Manta illusion inherits raw +425 max HP and +425 max mana.
    s.hero(am).use_item("item_manta").until_cast();
    s.advance(200.ms());
    let ill = s.illusion(am, 0);
    s.observe(ill).max_hp.assert_eq(1245);
    s.observe(ill).max_mana.assert_eq(764);

    // Backpack loses +425 HP/+425 mana immediately; after >5s, unbackpack mutes 6s.
    s.hero(am).backpack("item_soul_booster", 0);
    s.advance(100.ms());
    s.observe(am).max_hp.assert_eq(820);
    s.observe(am).max_mana.assert_eq(339);
    s.advance(5.2.s());
    s.hero(am).unbackpack("item_soul_booster", 0);
    s.advance(3.s());
    s.observe(am).max_hp.assert_eq(820);
    s.advance(3.2.s());
    s.observe(am).max_hp.assert_eq(1245);
    s.observe(am).max_mana.assert_eq(764);

    s.hero(am)
        .try_use_item("item_soul_booster")
        .expect_any_rejected();
}

/// Soul Booster on Huskar (Blood Magic) grants `+425` max HP while max mana remains `0`, and
/// auto-combines with Void Stone + Recipe into Octarine Core.
#[test]
fn soul_booster_huskar_blood_magic_zero_mana_and_octarine_combine() {
    let (mut s, [huskar, _foe]) = duel(Seat::rad(Hero::HUSKAR), Seat::dire(Hero::AXE).east(600));
    // L1 Huskar: STR 22 -> max_hp = 200 + 22*20 = 640, max_mana = 0 (Blood Magic).
    s.observe(huskar).max_hp.assert_eq(640);
    s.observe(huskar).max_mana.assert_eq(0);

    s.hero(huskar).item("item_soul_booster");
    s.advance(100.ms());
    s.observe(huskar).max_hp.assert_eq(1065);
    s.observe(huskar).max_mana.assert_eq(0);

    // Combines with Tiara of Selemene + Recipe -> Octarine Core.
    s.hero(huskar)
        .item("item_tiara_of_selemene")
        .item("item_recipe_octarine_core");
    s.advance(200.ms());
    s.observe(huskar)
        .item("item_octarine_core")
        .has
        .assert_true();
    s.observe(huskar)
        .item("item_soul_booster")
        .has
        .assert_false();
}
