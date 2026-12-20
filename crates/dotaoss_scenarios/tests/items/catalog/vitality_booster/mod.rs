//! Comprehensive parity scenarios for Vitality Booster (`item_vitality_booster`, Dota 7.42a build 7029).
//!
//! KV (`items.txt`): cost 1000, SecretShop = 1, passive `+250` max health.

mod legacy_non_vscript;

use dotaoss_proto::{HeroId, ItemId};
use dotaoss_testkit::{DurationExt, Interval, Seat, TestServer, arena_east};

use dotaoss_scenarios::helpers::fx;

#[test]
fn vitality_booster_grants_250_max_hp_preserves_hp_ratio_and_keeps_other_stats() {
    let (mut s, [lion, _]) =
        TestServer::arena([Seat::rad(HeroId::LION), Seat::dire(HeroId::SVEN).east(500)])
            .passive()
            .build();

    s.observe(lion).max_hp.assert_eq(560);
    s.observe(lion).max_mana.assert_eq(303);
    s.observe(lion).armor.assert_eq(fx(3));
    s.observe(lion).move_speed.assert_eq(fx(290));
    s.observe(lion).attack_damage.assert_eq(51);

    // Set to 50% HP (280 / 560), then equip Vitality Booster -> max_hp = 810, HP scales to 405.
    s.hero(lion).set_vitals(Some(280), None);
    s.hero(lion).item("item_vitality_booster");
    s.observe(lion)
        .item("item_vitality_booster")
        .has
        .assert_true();
    s.observe(lion).max_hp.assert_eq(810);
    s.observe(lion).hp.assert_in(Interval::data(
        "50% of 810 max_hp = 405 (±1 for 1 tick of 2.3/s regen / rounding)",
        405..=406,
    ));
    s.observe(lion).max_mana.assert_eq(303);
    s.observe(lion).armor.assert_eq(fx(3));
    s.observe(lion).move_speed.assert_eq(fx(290));
    s.observe(lion).attack_damage.assert_eq(51);
}

#[test]
fn vitality_booster_stacks_additively_with_second_copy() {
    let (s, [lion, _]) = TestServer::arena([
        Seat::rad(HeroId::LION)
            .item("item_vitality_booster")
            .item("item_vitality_booster"),
        Seat::dire(HeroId::SVEN).east(500),
    ])
    .passive()
    .build();

    s.observe(lion).max_hp.assert_eq(1060);
}

#[test]
fn vitality_booster_backpack_six_second_mute_and_drop_lifecycle() {
    let (mut s, [lion, _]) = TestServer::arena([
        Seat::rad(HeroId::LION).item("item_vitality_booster"),
        Seat::dire(HeroId::SVEN).east(500),
    ])
    .passive()
    .build();

    s.observe(lion).max_hp.assert_eq(810);

    // Stay in backpack past 5 s grace window, then unbackpack -> 6 s mute outside shop.
    s.hero(lion).backpack("item_vitality_booster", 0);
    s.advance(6.s());
    s.observe(lion).max_hp.assert_eq(560);

    s.hero(lion).unbackpack("item_vitality_booster", 0);
    s.advance(5.5.s());
    s.observe(lion).max_hp.assert_eq(560);
    s.advance(1.s());
    s.observe(lion).max_hp.assert_eq(810);

    s.hero(lion)
        .drop_item("item_vitality_booster", arena_east(30));
    s.advance(0.4.s());
    s.observe(lion)
        .item("item_vitality_booster")
        .has
        .assert_false();
    s.observe(lion).max_hp.assert_eq(560);
}

#[test]
#[ignore = "pv3 RED: moving active-slot item to backpack and back after 100 ms still triggers 6 s backpack mute on live Dota 7029 (max_hp act=560 at 5.5 s), while dotaoss grants 5 s first-entry grace and unmutes immediately (max_hp=810)"]
fn vitality_booster_active_to_backpack_and_back_after_100ms_still_mutes_6s() {
    let (mut s, [lion, _]) = TestServer::arena([
        Seat::rad(HeroId::LION).item("item_vitality_booster"),
        Seat::dire(HeroId::SVEN).east(500),
    ])
    .passive()
    .build();

    // Control: moving to backpack removes +250 max_hp immediately in both engines.
    s.observe(lion).max_hp.assert_eq(810);
    s.hero(lion).backpack("item_vitality_booster", 0);
    s.advance(100.ms());
    s.observe(lion).max_hp.assert_eq(560);

    // Moving an active-slot item back out after 100 ms must STILL incur the 6 s mute.
    s.hero(lion).unbackpack("item_vitality_booster", 0);
    s.advance(5.5.s());
    s.observe(lion).max_hp.assert_eq(560);
    s.advance(1.s());
    s.observe(lion).max_hp.assert_eq(810);
}

#[test]
fn vitality_booster_max_hp_inherited_by_manta_illusions() {
    let (mut s, [lion, _]) = TestServer::arena([
        Seat::rad(HeroId::LION)
            .item(ItemId::MANTA)
            .item("item_vitality_booster"),
        Seat::dire(HeroId::SVEN).east(500),
    ])
    .passive()
    .build();

    s.observe(lion).max_hp.assert_eq(1010);
    s.hero(lion).use_item(ItemId::MANTA).until_cast();
    s.advance(0.3.s());
    let illu = s.illusion(lion, 0);
    s.observe(illu).max_hp.assert_eq(1010);
}

#[test]
fn vitality_booster_persists_through_break_mute_and_ignored_when_borrowed() {
    let (mut s, [lion, ally]) = TestServer::arena([
        Seat::rad(HeroId::LION).item("item_vitality_booster"),
        Seat::rad(HeroId::LION).east(80),
    ])
    .passive()
    .build();

    s.hero(lion).break_passives(5.s()).mute(5.s());
    s.observe(lion).broken.assert_true();
    s.observe(lion).muted.assert_true();
    s.observe(lion).max_hp.assert_eq(810);

    s.hero(lion).put_item("item_vitality_booster", ally);
    s.advance(0.4.s());
    s.observe(lion)
        .item("item_vitality_booster")
        .has
        .assert_false();
    s.observe(ally)
        .item("item_vitality_booster")
        .has
        .assert_true();
    s.observe(lion).max_hp.assert_eq(560);
    s.observe(ally).max_hp.assert_eq(560);
}
