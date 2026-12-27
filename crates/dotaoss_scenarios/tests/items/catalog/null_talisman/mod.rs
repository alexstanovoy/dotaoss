//! Comprehensive Dota 7.42a (`build 7029`) parity tests for Null Talisman (`item_null_talisman`)
//! and `item_recipe_null_talisman`.
//!
//! Covers: exact passive stats (+5 INT, +2 STR, +2 AGI, +60 flat mana, +1.0 flat mana regen),
//! mana regen timeline vs control, auto-combine from Circlet + Mantle + Recipe, standalone
//! recipe edge cases, stacking copies, backpack + 6 s mute CD, drop, ally non-shareable mute,
//! Break/Mute invariance, and Manta illusion inheritance.

mod legacy_non_vscript;

use dotaoss_proto::{HeroId, ItemId, ItemSlot};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{ARENA_WEST, DurationExt, Interval, Seat, TestServer, offset};

#[test]
fn null_talisman_grants_exact_stats_mana_regen_and_stacks() {
    // L1 Lina (STR 21, AGI 21, INT 28): max_hp 620, max_mana 411, armor 21/6 = 7/2, dmg 53,
    // base mana_regen = 28*0.05 = 1.4/s.
    // +1 Null Talisman (+5 INT, +2 STR, +2 AGI, +60 mana, +1.0 mana regen):
    //   max_hp = 660 (+40), max_mana = 411 + 60 + 60 = 531 (+120),
    //   armor = 23/6, dmg = 58 (+5), mana_regen = 1.4 + 0.25 + 1.0 = 2.65/s.
    // +2 Null Talismans: max_hp = 700, max_mana = 651, armor = 25/6, dmg = 63.
    let (mut s, [lina_ctrl, lina_null]) = TestServer::arena([
        Seat::rad(HeroId::LINA),
        Seat::dire(HeroId::LINA)
            .east(500)
            .item("item_null_talisman"),
    ])
    .passive()
    .build();

    s.observe(lina_ctrl).max_hp.assert_eq(620);
    s.observe(lina_ctrl).max_mana.assert_eq(411);
    s.observe(lina_ctrl)
        .armor
        .assert_ratio(7, 2, "L1 Lina base armor 21/6");
    s.observe(lina_ctrl).attack_damage.assert_eq(53);

    s.observe(lina_null).max_hp.assert_eq(660);
    s.observe(lina_null).max_mana.assert_eq(531);
    s.observe(lina_null)
        .armor
        .assert_ratio(23, 6, "L1 Lina + Null armor 23/6");
    s.observe(lina_null).attack_damage.assert_eq(58);

    // Measure mana regen over 10 s from 100 mana: control +14 -> 114; Null +26.5 -> 126..127.
    s.hero(lina_ctrl).set_vitals(None, Some(100));
    s.hero(lina_null).set_vitals(None, Some(100));
    s.advance(10.s());
    s.observe(lina_ctrl)
        .mana
        .assert_in(Interval::data("100 + 10s * 1.4/s = 114", 113..=115));
    s.observe(lina_null)
        .mana
        .assert_in(Interval::data("100 + 10s * 2.65/s = 126.5", 126..=127));

    // Add 2nd Null Talisman -> stacks additively.
    s.hero(lina_null).item("item_null_talisman");
    s.advance(100.ms());
    s.observe(lina_null).max_hp.assert_eq(700);
    s.observe(lina_null).max_mana.assert_eq(651);
    s.observe(lina_null)
        .armor
        .assert_ratio(25, 6, "L1 Lina + 2x Null armor 25/6");
    s.observe(lina_null).attack_damage.assert_eq(63);
}

#[test]
fn null_talisman_auto_combines_from_components_and_recipe() {
    let (mut s, [lina, _foe]) = TestServer::arena([
        Seat::rad(HeroId::LINA),
        Seat::dire(HeroId::EARTHSHAKER).east(500),
    ])
    .passive()
    .build();

    s.hero(lina).item("item_circlet").item("item_mantle");
    s.advance(100.ms());
    s.observe(lina)
        .item("item_null_talisman")
        .has
        .assert_false();
    s.observe(lina).max_mana.assert_eq(471);

    s.hero(lina).item("item_recipe_null_talisman");
    s.advance(100.ms());
    s.observe(lina).item("item_null_talisman").has.assert_true();
    s.observe(lina).item("item_circlet").has.assert_false();
    s.observe(lina).item("item_mantle").has.assert_false();
    s.observe(lina)
        .item("item_recipe_null_talisman")
        .has
        .assert_false();
    s.observe(lina).max_mana.assert_eq(531);
    s.observe(lina).max_hp.assert_eq(660);
}

#[test]
fn null_talisman_standalone_recipe_grants_no_stats_and_is_non_activatable() {
    let (mut s, [lina, _foe]) = TestServer::arena([
        Seat::rad(HeroId::LINA).item("item_recipe_null_talisman"),
        Seat::dire(HeroId::EARTHSHAKER).east(500),
    ])
    .passive()
    .build();

    s.observe(lina)
        .item("item_recipe_null_talisman")
        .has
        .assert_true();
    s.observe(lina).max_hp.assert_eq(620);
    s.observe(lina).max_mana.assert_eq(411);
    s.observe(lina).attack_damage.assert_eq(53);

    s.hero(lina)
        .try_use_item("item_recipe_null_talisman")
        .expect_any_rejected();
}

#[test]
fn null_talisman_backpack_drop_ally_mute_break_and_illusion_inheritance() {
    let (mut s, [lina, ally, _foe]) = TestServer::arena([
        Seat::rad(HeroId::LINA)
            .level(10)
            .item(ItemId::MANTA)
            .item("item_null_talisman"),
        Seat::rad(HeroId::EARTHSHAKER).offset(0, 120),
        Seat::dire(HeroId::SNIPER).east(700),
    ])
    .passive()
    .build();

    // L10 Lina: INT 64 (+10 Manta +5 Null = 79 -> 75 + 79*12 + 60 flat = 1083 max mana).
    s.observe(lina).max_mana.assert_eq(1083);

    // Manta illusion inherits Null Talisman attributes AND flat +60 mana (1083 max mana).
    s.hero(lina).use_item(ItemId::MANTA).until_cast();
    s.advance(300.ms());
    let ill = s.illusion(lina, 0);
    s.observe(ill).max_mana.assert_eq(1083);

    // Break & Mute keep Null Talisman intact.
    s.hero(lina).break_passives(2.s()).mute(2.s());
    s.advance(200.ms());
    s.observe(lina).max_mana.assert_eq(1083);
    s.advance(2.2.s());

    // Backpack removes +120 max mana; wait > 5s then return for 6s mute.
    s.hero(lina)
        .move_item(ItemSlot::of::<1>(), ItemSlot::of::<6>());
    s.advance(5.5.s());
    s.observe(lina).max_mana.assert_eq(963);

    s.hero(lina)
        .move_item(ItemSlot::of::<6>(), ItemSlot::of::<1>());
    s.advance(2.s());
    s.observe(lina).max_mana.assert_eq(963);
    s.advance(4.5.s());
    s.observe(lina).max_mana.assert_eq(1083);

    // Non-shareable on ally Earthshaker (base max_mana 291).
    s.hero(lina).put_item("item_null_talisman", ally);
    s.advance(600.ms());
    s.observe(lina).max_mana.assert_eq(963);
    s.observe(ally).item("item_null_talisman").has.assert_true();
    s.observe(ally).max_mana.assert_eq(291);

    s.hero(ally)
        .drop_item("item_null_talisman", offset(ARENA_WEST, 0, 120));
    s.advance(600.ms());
    s.observe(ally)
        .item("item_null_talisman")
        .has
        .assert_false();
}
