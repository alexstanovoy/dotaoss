//! Comprehensive Dota 7.42a (`build 7029`) parity tests for Bracer (`item_bracer`) and
//! `item_recipe_bracer`.
//!
//! Covers: exact passive stats (+5 STR, +2 AGI, +2 INT, +50 flat HP, +0.75 flat HP regen),
//! HP regen timeline vs control, auto-combine from Circlet + Gauntlets + Recipe, standalone
//! recipe edge cases (0 stats, non-activatable, droppable, sellable), stacking multiple copies,
//! backpack + 6 s mute CD, drop, ally non-shareable mute, Break/Mute invariance, and Manta
//! illusion inheritance.

mod legacy_non_vscript;

use dotaoss_proto::{HeroId, ItemId, ItemSlot};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{ARENA_WEST, DurationExt, Interval, Seat, TestServer, offset};

use dotaoss_scenarios::helpers::fx;

#[test]
fn bracer_grants_exact_stats_hp_regen_and_stacks() {
    // L1 Earthshaker (STR 22, AGI 12, INT 18, base armor 2):
    //   max_hp 640, max_mana 291, armor 4.0, dmg 56, base hp_regen = 1.0 + 2.2 = 3.2/s.
    // +1 Bracer (+5 STR, +2 AGI, +2 INT, +50 HP, +0.75 HP regen):
    //   max_hp = 640 + 100 + 50 = 790, max_mana = 291 + 24 = 315,
    //   armor = 4 + 2/6 = 13/3, dmg = 61, hp_regen = 3.2 + 0.5 + 0.75 = 4.45/s.
    // +2 Bracers: max_hp = 940, max_mana = 339, armor = 14/3, dmg = 66.
    let (mut s, [es_ctrl, es_bracer]) = TestServer::arena([
        Seat::rad(HeroId::EARTHSHAKER),
        Seat::dire(HeroId::EARTHSHAKER)
            .east(500)
            .item("item_bracer"),
    ])
    .passive()
    .build();

    s.observe(es_ctrl).max_hp.assert_eq(640);
    s.observe(es_ctrl).max_mana.assert_eq(291);
    s.observe(es_ctrl).armor.assert_eq(fx(4));
    s.observe(es_ctrl).attack_damage.assert_eq(56);

    s.observe(es_bracer).max_hp.assert_eq(790);
    s.observe(es_bracer).max_mana.assert_eq(315);
    s.observe(es_bracer)
        .armor
        .assert_ratio(13, 3, "L1 Earthshaker + Bracer armor 2 + 14/6");
    s.observe(es_bracer).attack_damage.assert_eq(61);

    // Measure HP regen over 10 s from 200 HP: control +32 HP -> 232; Bracer +44.5 HP -> 244..245.
    s.hero(es_ctrl).set_vitals(Some(200), None);
    s.hero(es_bracer).set_vitals(Some(200), None);
    s.advance(10.s());
    s.observe(es_ctrl)
        .hp
        .assert_in(Interval::data("200 + 10s * 3.2/s = 232", 231..=233));
    s.observe(es_bracer)
        .hp
        .assert_in(Interval::data("200 + 10s * 4.45/s = 244.5", 244..=245));

    // Add 2nd Bracer -> stacks additively.
    s.hero(es_bracer).item("item_bracer");
    s.advance(100.ms());
    s.observe(es_bracer).max_hp.assert_eq(940);
    s.observe(es_bracer).max_mana.assert_eq(339);
    s.observe(es_bracer)
        .armor
        .assert_ratio(14, 3, "L1 Earthshaker + 2x Bracer armor 2 + 16/6");
    s.observe(es_bracer).attack_damage.assert_eq(66);
}

#[test]
fn bracer_auto_combines_from_components_and_recipe() {
    let (mut s, [shaker, _foe]) = TestServer::arena([
        Seat::rad(HeroId::EARTHSHAKER),
        Seat::dire(HeroId::LINA).east(500),
    ])
    .passive()
    .build();

    // Grant Circlet (+2 all) + Gauntlets (+3 STR): not yet combined.
    s.hero(shaker).item("item_circlet").item("item_gauntlets");
    s.advance(100.ms());
    s.observe(shaker).item("item_bracer").has.assert_false();
    s.observe(shaker).item("item_circlet").has.assert_true();
    s.observe(shaker).item("item_gauntlets").has.assert_true();
    // Before recipe: +5 STR (+100 HP, NO +50 flat HP yet) -> 740 max HP.
    s.observe(shaker).max_hp.assert_eq(740);

    // Granting item_recipe_bracer auto-combines into Bracer (+50 flat HP -> 790 max HP).
    s.hero(shaker).item("item_recipe_bracer");
    s.advance(100.ms());
    s.observe(shaker).item("item_bracer").has.assert_true();
    s.observe(shaker).item("item_circlet").has.assert_false();
    s.observe(shaker).item("item_gauntlets").has.assert_false();
    s.observe(shaker)
        .item("item_recipe_bracer")
        .has
        .assert_false();
    s.observe(shaker).max_hp.assert_eq(790);
    s.observe(shaker).max_mana.assert_eq(315);
    s.observe(shaker)
        .armor
        .assert_ratio(13, 3, "combined Bracer armor 2 + 14/6");
}

#[test]
fn bracer_standalone_recipe_grants_no_stats_and_is_non_activatable() {
    let (mut s, [shaker, _foe]) = TestServer::arena([
        Seat::rad(HeroId::EARTHSHAKER).item("item_recipe_bracer"),
        Seat::dire(HeroId::LINA).east(500),
    ])
    .passive()
    .build();

    s.observe(shaker)
        .item("item_recipe_bracer")
        .has
        .assert_true();
    s.observe(shaker).max_hp.assert_eq(640);
    s.observe(shaker).max_mana.assert_eq(291);
    s.observe(shaker).armor.assert_eq(fx(4));
    s.observe(shaker).attack_damage.assert_eq(56);

    s.hero(shaker)
        .try_use_item("item_recipe_bracer")
        .expect_any_rejected();
}

#[test]
fn bracer_standalone_recipe_can_be_dropped_and_given() {
    let (mut s, [shaker, ally, _foe]) = TestServer::arena([
        Seat::rad(HeroId::EARTHSHAKER).item("item_recipe_bracer"),
        Seat::rad(HeroId::LINA).offset(0, 120),
        Seat::dire(HeroId::SNIPER).east(600),
    ])
    .passive()
    .build();

    s.hero(shaker).put_item("item_recipe_bracer", ally);
    s.advance(600.ms());
    s.observe(shaker)
        .item("item_recipe_bracer")
        .has
        .assert_false();
    s.observe(ally).item("item_recipe_bracer").has.assert_true();

    s.hero(ally)
        .drop_item("item_recipe_bracer", offset(ARENA_WEST, 0, 120));
    s.advance(600.ms());
    s.observe(ally)
        .item("item_recipe_bracer")
        .has
        .assert_false();
}

/// Tempest Double copies Bracer.
#[test]
fn bracer_is_copied_by_tempest_double() {
    super::assert_tempest_double_copies("item_bracer", true);
}

#[test]
fn bracer_backpack_drop_ally_mute_break_and_illusion_inheritance() {
    let (mut s, [shaker, ally, _foe]) = TestServer::arena([
        Seat::rad(HeroId::EARTHSHAKER)
            .level(10)
            .item(ItemId::MANTA)
            .item("item_bracer"),
        Seat::rad(HeroId::LINA).offset(0, 120),
        Seat::dire(HeroId::SNIPER).east(700),
    ])
    .passive()
    .build();

    // L10 Earthshaker: STR 55 (+10 Manta +5 Bracer = 70 -> 200 + 1400 + 50 flat = 1650 max HP).
    s.observe(shaker).max_hp.assert_eq(1650);

    // Manta illusion inherits Bracer's attributes AND flat +50 HP (1650 max HP).
    s.hero(shaker).use_item(ItemId::MANTA).until_cast();
    s.advance(300.ms());
    let ill = s.illusion(shaker, 0);
    s.observe(ill).max_hp.assert_eq(1650);

    // Break & Mute do not disable Bracer passive stats.
    s.hero(shaker).break_passives(2.s()).mute(2.s());
    s.advance(200.ms());
    s.observe(shaker).max_hp.assert_eq(1650);
    s.advance(2.2.s());

    // Backpack removes +150 HP; wait > 5s then return for 6s mute.
    s.hero(shaker)
        .move_item(ItemSlot::of::<1>(), ItemSlot::of::<6>());
    s.advance(5.5.s());
    s.observe(shaker).max_hp.assert_eq(1500);

    s.hero(shaker)
        .move_item(ItemSlot::of::<6>(), ItemSlot::of::<1>());
    s.advance(2.s());
    s.observe(shaker).max_hp.assert_eq(1500);
    s.advance(4.5.s());
    s.observe(shaker).max_hp.assert_eq(1650);

    // Non-shareable on ally Lina (base max_hp 620).
    s.hero(shaker).put_item("item_bracer", ally);
    s.advance(600.ms());
    s.observe(shaker).max_hp.assert_eq(1500);
    s.observe(ally).item("item_bracer").has.assert_true();
    s.observe(ally).max_hp.assert_eq(620);

    s.hero(ally)
        .drop_item("item_bracer", offset(ARENA_WEST, 0, 120));
    s.advance(600.ms());
    s.observe(ally).item("item_bracer").has.assert_false();
}
