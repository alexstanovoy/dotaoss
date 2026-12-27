//! Comprehensive Dota 7.42a (`build 7029`) oracle-verified black-box E2E tests for
//! Void Stone (`item_void_stone`).
//!
//! Build 7029 KV: cost `700`, `SecretShop = 1`, passive `bonus_mana_regen = 1.75`.

mod legacy_non_vscript;

use dotaoss_proto::{HeroId, ItemId};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{ARENA_WEST, DurationExt, Interval, Seat, TestServer};

/// Void Stone grants `+1.75` mana regen/s and stacks linearly across multiple copies.
///
/// L1 Sven has 16 INT (`0.80` mana/s base regen, 0 hero base mana regen):
/// - 0 Void Stones: `0.80/s * 10s = +8.0` mana (10 -> 18).
/// - 1 Void Stone: `(0.80 + 1.75)/s * 10s = +25.5` mana (10 -> 35..=36).
/// - 2 Void Stones: `(0.80 + 3.50)/s * 10s = +43.0` mana (10 -> 53).
#[test]
fn void_stone_grants_1_75_mana_regen_and_stacks_across_copies() {
    let (mut s, [sven, _foe]) =
        TestServer::arena([Seat::rad(HeroId::SVEN), Seat::dire(HeroId::PUDGE).east(800)])
            .passive()
            .build();

    // Control: 0 Void Stones -> +8.0 mana over 10s (10 -> 18).
    s.hero(sven).set_vitals(None, Some(10));
    s.advance(10.s());
    s.observe(sven).mana.assert_eq(18);

    // 1 Void Stone -> +25.5 mana over 10s (10 -> 35..=36).
    s.hero(sven)
        .item("item_void_stone")
        .set_vitals(None, Some(10));
    s.advance(10.s());
    s.observe(sven).mana.assert_in(Interval::data(
        "Sven + 1 Void Stone: (0.80 + 1.75) * 10s = 25.5 from 10",
        35..=36,
    ));

    // 2 Void Stones -> +43.0 mana over 10s (10 -> 53).
    s.hero(sven)
        .item("item_void_stone")
        .set_vitals(None, Some(10));
    s.advance(10.s());
    s.observe(sven).mana.assert_in(Interval::data(
        "Sven + 2 Void Stones: (0.80 + 3.50) * 10s = 43.0 from 10",
        52..=53,
    ));
}

/// Void Stone's mana regen persists under Mute and Break, stops immediately when moved to
/// backpack or dropped on the ground, and stays muted for 6s on unbackpack outside fountain.
#[test]
fn void_stone_ignores_mute_and_break_and_stops_in_backpack_or_drop() {
    let (mut s, [sven, _foe]) = TestServer::arena([
        Seat::rad(HeroId::SVEN).item("item_void_stone"),
        Seat::dire(HeroId::PUDGE).east(800),
    ])
    .passive()
    .build();

    // Under Mute + Break: still regens 2.55/s * 4s = +10.2 mana (10 -> 20..=21).
    s.hero(sven)
        .mute(5.s())
        .break_passives(5.s())
        .set_vitals(None, Some(10));
    s.advance(4.s());
    s.observe(sven).muted.assert_true();
    s.observe(sven).broken.assert_true();
    s.observe(sven).mana.assert_in(Interval::data(
        "Void Stone under Mute+Break: 2.55 * 4s = 10.2 from 10",
        20..=21,
    ));

    // Backpack -> drops back to base 0.80/s * 10s = +8.0 mana (10 -> 18).
    s.advance(1.2.s());
    s.hero(sven)
        .backpack("item_void_stone", 0)
        .set_vitals(None, Some(10));
    s.advance(10.s());
    s.observe(sven).mana.assert_eq(18);

    // Unbackpack outside fountain -> muted for first 4s (0.80 * 4 = +3.2 -> 13..=14),
    // then active after 6s mute expires (2.55 * 4 = +10.2 -> 20..=21).
    s.hero(sven)
        .unbackpack("item_void_stone", 0)
        .set_vitals(None, Some(10));
    s.advance(4.s());
    s.observe(sven).mana.assert_in(Interval::data(
        "Unbackpacked Void Stone muted for 4s: 0.80 * 4 = 3.2 from 10",
        13..=14,
    ));

    s.advance(2.3.s());
    s.hero(sven).set_vitals(None, Some(10));
    s.advance(4.s());
    s.observe(sven).mana.assert_in(Interval::data(
        "Void Stone restored after 6s mute: 2.55 * 4 = 10.2 from 10",
        20..=21,
    ));

    // Drop adjacent on ground -> drops back to base 0.80/s * 10s = +8.0 (10 -> 18).
    s.hero(sven).drop_item("item_void_stone", ARENA_WEST);
    s.advance(200.ms());
    s.observe(sven).item("item_void_stone").has.assert_false();
    s.hero(sven).set_vitals(None, Some(10));
    s.advance(10.s());
    s.observe(sven).mana.assert_eq(18);
}

/// Manta illusions inherit flat mana regeneration from Void Stone (`+1.75/s` each, matching
/// live Dota 7029).
///
/// L1 Sven + Manta (+10 INT -> 26 INT => 1.30 mana/s, 387 max mana) + 2x Void Stone (+3.50/s):
/// Casting Manta spends 125 mana -> hero and illusion start near 262 mana.
/// Over 10s both hero and illusion regen `(1.30 + 3.50) * 10s = +48` mana (~310..=312).
#[test]
fn void_stone_flat_mana_regen_is_inherited_by_manta_illusions() {
    let (mut s, [sven, _foe]) = TestServer::arena([
        Seat::rad(HeroId::SVEN)
            .item(ItemId::MANTA)
            .item("item_void_stone")
            .item("item_void_stone"),
        Seat::dire(HeroId::PUDGE).east(800),
    ])
    .passive()
    .build();

    s.hero(sven).use_item(ItemId::MANTA).until_cast();
    s.advance(200.ms());
    let ill = s.illusion(sven, 0);
    s.advance(10.s());

    s.observe(sven).mana.assert_in(Interval::data(
        "Hero with Manta + 2 Void Stones: 262 + 4.80 * 10.2s = 310.96",
        310..=312,
    ));
    s.observe(ill).mana.assert_in(Interval::data(
        "Manta illusion inherits Void Stone mana regen: 262 + 4.80 * 10s = 310",
        309..=311,
    ));
}
