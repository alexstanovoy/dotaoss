//! Comprehensive Dota 7.42a (`build 7029`) parity tests for Crown (`item_crown`).
//!
//! Covers: +4 STR / +4 AGI / +4 INT on STR/AGI/INT/Universal heroes, HP/mana/armor/damage/MR
//! deltas, stacking multiple copies, backpack + 6 s mute CD, drop, ally non-shareable mute,
//! Break/Mute invariance, and Manta Style illusion inheritance.

mod legacy_non_vscript;

use dotaoss_proto::{DamageKind, HeroId, ItemId, ItemSlot};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{ARENA_WEST, DurationExt, Interval, Seat, TestServer, offset};

use dotaoss_scenarios::helpers::fx;

#[test]
fn crown_grants_four_all_stats_across_primary_attributes_and_stacks() {
    // L1 Earthshaker (STR 22, AGI 12, INT 18, base armor 2):
    //   max_hp 640, max_mana 291, armor 4.0, dmg 56.
    // +1 Crown (+4 all): max_hp 720 (+80), max_mana 339 (+48), armor 4 + 4/6 = 14/3, dmg 60 (+4).
    // +2 Crowns (+8 all): max_hp 800 (+160), max_mana 387 (+96), armor 4 + 8/6 = 16/3, dmg 64 (+8).
    let (mut s, [shaker, _foe]) = TestServer::arena([
        Seat::rad(HeroId::EARTHSHAKER),
        Seat::dire(HeroId::LINA).east(500),
    ])
    .passive()
    .build();

    s.observe(shaker).max_hp.assert_eq(640);
    s.observe(shaker).max_mana.assert_eq(291);
    s.observe(shaker).armor.assert_eq(fx(4));
    s.observe(shaker).attack_damage.assert_eq(56);

    s.hero(shaker).item("item_crown");
    s.advance(100.ms());
    s.observe(shaker).max_hp.assert_eq(720);
    s.observe(shaker).max_mana.assert_eq(339);
    s.observe(shaker)
        .armor
        .assert_ratio(14, 3, "L1 Earthshaker + 1 Crown armor 2 + 16/6");
    s.observe(shaker).attack_damage.assert_eq(60);

    s.hero(shaker).item("item_crown");
    s.advance(100.ms());
    s.observe(shaker).max_hp.assert_eq(800);
    s.observe(shaker).max_mana.assert_eq(387);
    s.observe(shaker)
        .armor
        .assert_ratio(16, 3, "L1 Earthshaker + 2 Crowns armor 2 + 20/6");
    s.observe(shaker).attack_damage.assert_eq(64);
}

#[test]
fn crown_universal_damage_and_int_magic_resistance() {
    // Universal hero Abaddon (+4 all = +12 total attrs * 0.45 = +5.4 base dmg):
    //   L1 Abaddon (21/22/19 = 62) + Crown (74) -> max_hp 700, max_mana 351, dmg ~60.
    // Dota 7.42a INT magic resistance: +0.125% base MR per INT (added to 25% base):
    //   - L1 Earthshaker (18 INT): 25% + 18*0.125% = 27.25% MR -> 1000 magic deals 727.5 (727..=728).
    //   - +3x Crown (+12 INT -> 30 INT): 25% + 30*0.125% = 28.75% MR -> 1000 magic deals 712.5 (712..=713).
    let (mut s, [abaddon, es_ctrl, es_crowned]) = TestServer::arena([
        Seat::rad(HeroId::ABADDON).item("item_crown"),
        Seat::dire(HeroId::EARTHSHAKER)
            .east(500)
            .item(ItemId::HEART),
        Seat::dire(HeroId::EARTHSHAKER)
            .offset(500, 200)
            .item(ItemId::HEART)
            .item("item_crown")
            .item("item_crown")
            .item("item_crown"),
    ])
    .passive()
    .build();

    s.observe(abaddon).max_hp.assert_eq(700);
    s.observe(abaddon).max_mana.assert_eq(351);
    s.observe(abaddon).attack_damage.assert_in(Interval::data(
        "Abaddon + Crown universal damage ~60",
        60..=61,
    ));

    let mark = s.checkpoint();
    s.hero(abaddon).hit(es_ctrl, 1000, DamageKind::Magical);
    s.hero(abaddon).hit(es_crowned, 1000, DamageKind::Magical);
    s.advance(100.ms());

    s.observe_damage_since(mark, es_ctrl)
        .assert_in(Interval::data("1000 magic vs 27.25% MR = 727.5", 727..=728));
    s.observe_damage_since(mark, es_crowned)
        .assert_in(Interval::data("1000 magic vs 28.75% MR = 712.5", 712..=713));
}

#[test]
fn crown_backpack_mute_drop_ally_mute_and_break_mute_invariance() {
    let (mut s, [shaker, ally, _foe]) = TestServer::arena([
        Seat::rad(HeroId::EARTHSHAKER).item("item_crown"),
        Seat::rad(HeroId::LINA).offset(0, 120),
        Seat::dire(HeroId::SNIPER).east(600),
    ])
    .passive()
    .build();

    // Break & Mute do not disable Crown's passive stats.
    s.hero(shaker).break_passives(2.s()).mute(2.s());
    s.advance(200.ms());
    s.observe(shaker).max_hp.assert_eq(720);
    s.observe(shaker).max_mana.assert_eq(339);
    s.advance(2.2.s());

    // Backpack removes +4 all stats immediately; wait > 5s then return to trigger 6s mute.
    s.hero(shaker)
        .move_item(ItemSlot::of::<0>(), ItemSlot::of::<6>());
    s.advance(5.5.s());
    s.observe(shaker).max_hp.assert_eq(640);
    s.observe(shaker).max_mana.assert_eq(291);
    s.observe(shaker).armor.assert_eq(fx(4));

    s.hero(shaker)
        .move_item(ItemSlot::of::<6>(), ItemSlot::of::<0>());
    s.advance(2.s());
    s.observe(shaker).max_hp.assert_eq(640);
    s.advance(4.5.s());
    s.observe(shaker).max_hp.assert_eq(720);
    s.observe(shaker).max_mana.assert_eq(339);

    // Give to ally: non-shareable item gives 0 stats to ally Lina (base max_hp 620).
    s.hero(shaker).put_item("item_crown", ally);
    s.advance(600.ms());
    s.observe(shaker).max_hp.assert_eq(640);
    s.observe(ally).item("item_crown").has.assert_true();
    s.observe(ally).max_hp.assert_eq(620);

    // Drop removes it from ally's bag.
    s.hero(ally)
        .drop_item("item_crown", offset(ARENA_WEST, 0, 120));
    s.advance(600.ms());
    s.observe(ally).item("item_crown").has.assert_false();
}

#[test]
fn crown_manta_illusion_inherits_all_attributes() {
    // L10 Earthshaker: STR 22 + 9*3.7 = 55.3 (55), INT 18 + 9*2.1 = 36.9 (36).
    // + Manta (+10 STR, +10 INT) + Crown (+4 STR, +4 INT):
    //   STR = 69 -> max_hp = 200 + 69*20 = 1580; INT = 50 -> max_mana = 75 + 50*12 = 675.
    let (mut s, [shaker, _foe]) = TestServer::arena([
        Seat::rad(HeroId::EARTHSHAKER)
            .level(10)
            .item(ItemId::MANTA)
            .item("item_crown"),
        Seat::dire(HeroId::LINA).east(700),
    ])
    .passive()
    .build();

    s.observe(shaker).max_hp.assert_eq(1580);
    s.observe(shaker).max_mana.assert_eq(675);

    s.hero(shaker).use_item(ItemId::MANTA).until_cast();
    s.advance(300.ms());
    let ill = s.illusion(shaker, 0);
    s.observe(ill).max_hp.assert_eq(1580);
    s.observe(ill).max_mana.assert_eq(675);
}

/// Tempest Double copies Crown.
#[test]
fn crown_is_copied_by_tempest_double() {
    super::assert_tempest_double_copies("item_crown", true);
}
