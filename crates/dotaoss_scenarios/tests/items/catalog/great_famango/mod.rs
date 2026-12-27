//! Comprehensive Dota 7.42a (`build 7029`) oracle-verified black-box E2E tests for
//! Great Healing Lotus (`item_great_famango` + `item_recipe_great_famango`).
//!
//! Build 7029 KV: unpurchasable (`ItemPurchasable = 0`), `ItemRecipeConsumesCharges = 1`
//! (`3x item_famango -> item_great_famango`, `2x item_great_famango -> item_greater_famango`),
//! `ItemStackableMax = 2`, `AbilityCooldown = 5`, `AbilitySharedCooldown = "famango"`,
//! `AbilityCastRange = 400`, `replenish_amount = 400`, `ItemShareability = ITEM_FULLY_SHAREABLE`,
//! `IsTempestDoubleClonable = 0`.

mod legacy_non_vscript;

use dotaoss_proto::{ControlKind, HeroId};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{DurationExt, Interval, Seat, TestServer};

/// Great Healing Lotus restores `+400` HP and `+400` mana on self or ally within `400u + hull`,
/// shares a `5s` cooldown with Healing Lotus, auto-combines from `3x item_famango`, upgrades
/// via `2x item_great_famango -> item_greater_famango`, ignores Silence, and is blocked by Mute.
#[test]
fn great_famango_restore_400_self_ally_hull_reach_shared_cd_and_upgrade() {
    // Use L5 Mars (STR 23+14.8=37 -> HP 940, INT 21+9.6=30 -> Mana 435+200 Energy Booster = 635)
    // so both +400 HP and +400 mana fit without capping!
    let (mut s, [hero, ally, _foe]) = TestServer::arena([
        Seat::rad(HeroId::MARS).level(5).item("item_energy_booster"),
        Seat::rad(HeroId::MARS)
            .east(430)
            .level(5)
            .item("item_energy_booster"),
        Seat::dire(HeroId::PUDGE).east(1200),
    ])
    .passive()
    .build();

    // Grant 3x item_famango after build so both engines execute the charge-consuming auto-combine live.
    s.hero(hero)
        .item("item_famango")
        .item("item_famango")
        .item("item_famango");
    s.advance(100.ms());

    // 3x item_famango auto-combined into 1x item_great_famango.
    s.observe(hero).item("item_great_famango").has.assert_true();
    s.observe(hero).item("item_famango").has.assert_false();

    // Self-use restores +400 HP (100 -> 500) & +400 mana (50 -> 450).
    s.hero(hero).set_vitals(Some(100), Some(50));
    s.hero(hero).use_item("item_great_famango").until_cast();
    s.observe(hero)
        .item("item_great_famango")
        .has
        .assert_false();
    s.observe(hero).hp.assert_in(Interval::data(
        "Great Lotus self +400 HP from 100 (+ ~0.2 regen)",
        500..=502,
    ));
    s.observe(hero).mana.assert_in(Interval::data(
        "Great Lotus self +400 mana from 50 (+ ~0.1 regen)",
        450..=451,
    ));

    // Wait out 5s CD; Mute blocks use; Silence allows ally cast at 430u (400 range + hull reach!).
    s.advance(5.2.s());
    s.hero(hero).item("item_great_famango").mute(2.s());
    s.advance(100.ms());
    s.hero(hero)
        .try_use_item("item_great_famango")
        .allow_rejected();
    s.advance(100.ms());
    s.observe(hero).item("item_great_famango").has.assert_true();

    s.advance(2.1.s());
    s.hero(ally).set_vitals(Some(100), Some(50));
    s.hero(hero).control(hero, ControlKind::Silence, 2.s());
    s.advance(100.ms());
    s.observe(hero).silenced.assert_true();
    s.hero(hero)
        .use_item_on("item_great_famango", ally)
        .until_cast();
    s.observe(hero)
        .item("item_great_famango")
        .has
        .assert_false();
    s.observe(ally).hp.assert_in(Interval::data(
        "Great Lotus ally +400 HP from 100 at 430u (+ ~0.2 regen)",
        500..=502,
    ));
    s.observe(ally).mana.assert_in(Interval::data(
        "Great Lotus ally +400 mana from 50 at 430u (+ ~0.1 regen)",
        450..=451,
    ));

    // 2x item_great_famango auto-combines into item_greater_famango (`ItemRecipeConsumesCharges = 1`).
    s.advance(5.2.s());
    s.hero(hero)
        .item("item_great_famango")
        .item("item_great_famango");
    s.advance(100.ms());
    s.observe(hero)
        .item("item_greater_famango")
        .has
        .assert_true();
    s.observe(hero)
        .item("item_great_famango")
        .has
        .assert_false();
}

/// Great Healing Lotus is fully shareable (`give_item` to ally lets ally consume it for `+400`
/// HP/mana) and scales with Holy Locket (`+10%` passive heal amp in 7.42a -> `+440` HP).
#[test]
fn great_famango_fully_shareable_and_holy_locket_heal_amp() {
    let (mut s, [hero, ally, _foe]) = TestServer::arena([
        Seat::rad(HeroId::MARS).item("item_great_famango"),
        Seat::rad(HeroId::MARS)
            .east(120)
            .level(5)
            .item("item_holy_locket")
            .item("item_energy_booster"),
        Seat::dire(HeroId::PUDGE).east(1200),
    ])
    .passive()
    .build();

    // Give Great Healing Lotus to ally -> ally owns/uses it cleanly with Holy Locket (+10% -> +440 HP)!
    s.hero(hero).put_item("item_great_famango", ally);
    s.advance(400.ms());
    s.observe(hero)
        .item("item_great_famango")
        .has
        .assert_false();
    s.observe(ally).item("item_great_famango").has.assert_true();

    s.hero(ally).set_vitals(Some(100), Some(50));
    s.hero(ally).use_item("item_great_famango").until_cast();
    s.observe(ally)
        .item("item_great_famango")
        .has
        .assert_false();
    s.observe(ally).hp.assert_in(Interval::data(
        "Ally Great Lotus + Holy Locket (+10%): 100 + 440 = 540",
        540..=542,
    ));
    s.observe(ally).mana.assert_in(Interval::data(
        "Ally Great Lotus mana (unamplified): 50 + 400 = 450",
        450..=452,
    ));
}

/// Great Healing Lotus and Healing Lotus share the `"famango"` cooldown: eating a Great Healing
/// Lotus puts the carried Healing Lotus on the same `5s` (`4.50 s` in `dotaoss`, `4.51 s` on live
/// 7029's 10 Hz cooldown clock at `+0.5 s`), so it cannot be used while that runs.
#[test]
fn great_famango_puts_famango_on_its_5s_shared_cooldown() {
    let (mut s, [hero, _foe]) = TestServer::arena([
        Seat::rad(HeroId::MARS)
            .level(5)
            .item("item_energy_booster")
            .item("item_great_famango")
            .item("item_famango"),
        Seat::dire(HeroId::PUDGE).east(800),
    ])
    .passive()
    .build();

    s.hero(hero).set_vitals(Some(100), Some(50));
    s.hero(hero).use_item("item_great_famango").until_cast();
    s.observe(hero).hp.assert_in(Interval::data(
        "Great Healing Lotus restores +400 HP (100 -> 500)",
        500..=502,
    ));

    s.advance(500.ms());
    s.observe(hero)
        .item("item_famango")
        .cooldown
        .assert_eq_10hz(4_500.ms());
    s.hero(hero).try_use_item("item_famango").allow_rejected();
    s.advance(300.ms());
    s.observe(hero).item("item_famango").has.assert_true();
}

/// Tempest Double does not copy Great Healing Lotus (`IsTempestDoubleClonable = 0`), though it copies the
/// Ogre Axe beside it.
#[test]
fn great_famango_is_not_copied_by_tempest_double() {
    super::assert_tempest_double_copies("item_great_famango", false);
}

/// Live Dota 7029: Orb of Frost (-15% heal reduction) reduces Great Healing Lotus's HP heal
/// from 400 to 340 while leaving its +400 mana restore untouched.
#[test]
fn great_famango_heal_reduced_by_orb_of_frost() {
    let (mut s, [hero, foe]) = TestServer::arena([
        Seat::rad(HeroId::MARS)
            .level(5)
            .item("item_energy_booster")
            .item("item_great_famango"),
        Seat::dire(HeroId::SVEN).east(120).item("item_orb_of_frost"),
    ])
    .passive()
    .build();
    s.hero(foe).attack(hero).until_hit_on(hero);
    s.hero(foe).stop();
    s.advance(100.ms());
    s.observe(hero)
        .has_effect(dotaoss_proto::EffectId::FROST)
        .assert_true();
    s.hero(hero).set_vitals(Some(100), Some(50));
    s.hero(hero).use_item("item_great_famango").until_cast();
    s.observe(hero).hp.assert_in(Interval::data(
        "Great Lotus under Orb of Frost -15%: 100 + 340 = 440",
        439..=442,
    ));
    s.observe(hero).mana.assert_in(Interval::data(
        "Great Lotus mana unaffected by Orb of Frost: 50 + 400 = 450",
        449..=452,
    ));
}
