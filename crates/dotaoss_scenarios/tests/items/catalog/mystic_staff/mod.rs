//! Comprehensive Dota 7.42a (`build 7029`) parity tests for Mystic Staff (`item_mystic_staff`).
//!
//! Covers: +25 INT (+300 max mana, +25 dmg on INT heroes, +1.25 mana regen/s, +3.125% base MR),
//! non-INT damage invariance, stacking copies, backpack + 6 s mute CD, drop, ally non-shareable
//! mute, Break/Mute invariance, and Manta Style illusion inheritance.

mod legacy_non_vscript;

use dotaoss_proto::{DamageKind, HeroId, ItemId, ItemSlot};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{ARENA_WEST, DurationExt, Interval, Seat, TestServer, offset};

#[test]
fn mystic_staff_grants_twenty_five_int_and_stacks_additively() {
    // L1 Lina (INT 28 -> max_mana 411, dmg 21..29 + 28 = 53 mid).
    // +1 Mystic Staff (+25 INT -> 53): max_mana 711 (+300), dmg 78 (+25).
    // +2 Mystic Staves (+50 INT -> 78): max_mana 1011 (+600), dmg 103 (+50).
    let (mut s, [lina, _foe]) = TestServer::arena([
        Seat::rad(HeroId::LINA),
        Seat::dire(HeroId::EARTHSHAKER).east(500),
    ])
    .passive()
    .build();

    s.observe(lina).max_mana.assert_eq(411);
    s.observe(lina).attack_damage.assert_eq(53);

    s.hero(lina).item("item_mystic_staff");
    s.advance(100.ms());
    s.observe(lina).max_mana.assert_eq(711);
    s.observe(lina).attack_damage.assert_eq(78);

    s.hero(lina).item("item_mystic_staff");
    s.advance(100.ms());
    s.observe(lina).max_mana.assert_eq(1011);
    s.observe(lina).attack_damage.assert_eq(103);
}

#[test]
fn mystic_staff_mana_regen_magic_resist_and_non_int_damage() {
    // L1 Earthshaker (STR, INT 18 -> max_mana 291, base mana_regen 0.25 + 18*0.05 = 1.15/s, dmg 56):
    // +1 Mystic Staff (+25 INT -> 43 INT):
    //   - max_mana = 591 (+300)
    //   - attack_damage unchanged = 56 (+40 from Heart -> 96 on both ctrl & staff!)
    //   - mana_regen = 0.25 + 43*0.05 = 2.40/s (over 10s: +24.0 vs +11.5 ctrl)
    //   - MR (7.42a: 25% + 0.125%*INT):
    //     18 INT -> 27.25% MR -> 1000 magic deals 727.5 (727..=728)
    //     43 INT -> 30.375% MR -> 1000 magic deals 696.25 (696..=697).
    let (mut s, [caster, es_ctrl, es_staff]) = TestServer::arena([
        Seat::rad(HeroId::LINA),
        Seat::dire(HeroId::EARTHSHAKER)
            .east(500)
            .item(ItemId::VITALITY_BOOSTER)
            .item(ItemId::VITALITY_BOOSTER),
        Seat::dire(HeroId::EARTHSHAKER)
            .offset(500, 200)
            .item(ItemId::VITALITY_BOOSTER)
            .item(ItemId::VITALITY_BOOSTER)
            .item("item_mystic_staff"),
    ])
    .passive()
    .build();

    s.observe(es_staff).max_mana.assert_eq(591);
    s.observe(es_staff).attack_damage.assert_eq(56);

    // Measure mana regen over 10 s from 100 mana.
    s.hero(es_ctrl).set_vitals(None, Some(100));
    s.hero(es_staff).set_vitals(None, Some(100));
    s.advance(10.s());
    s.observe(es_ctrl)
        .mana
        .assert_in(Interval::data("100 + 10s * 1.15/s = 111.5", 111..=112));
    s.observe(es_staff)
        .mana
        .assert_in(Interval::data("100 + 10s * 2.40/s = 124.0", 123..=125));

    // Measure +3.125% base INT MR on 1000 raw magical hit.
    let mark = s.checkpoint();
    s.hero(caster).hit(es_ctrl, 1000, DamageKind::Magical);
    s.hero(caster).hit(es_staff, 1000, DamageKind::Magical);
    s.advance(100.ms());
    s.observe_damage_since(mark, es_ctrl)
        .assert_in(Interval::data("1000 magic vs 27.25% MR = 727.5", 727..=728));
    s.observe_damage_since(mark, es_staff)
        .assert_in(Interval::data(
            "1000 magic vs 30.375% MR = 696.25",
            696..=697,
        ));
}

#[test]
fn mystic_staff_backpack_drop_ally_mute_break_and_illusion_inheritance() {
    let (mut s, [lina, ally, _foe]) = TestServer::arena([
        Seat::rad(HeroId::LINA)
            .level(10)
            .item(ItemId::MANTA)
            .item("item_mystic_staff"),
        Seat::rad(HeroId::EARTHSHAKER).offset(0, 120),
        Seat::dire(HeroId::SNIPER).east(700),
    ])
    .passive()
    .build();

    // L10 Lina INT = 28 + 9*4 = 64; +Manta(+10) +MysticStaff(+25) = 99 -> max_mana = 75 + 99*12 = 1263.
    s.observe(lina).max_mana.assert_eq(1263);

    // Manta illusion inherits full +25 INT (max_mana = 1263).
    s.hero(lina).use_item(ItemId::MANTA).until_cast();
    s.advance(300.ms());
    let ill = s.illusion(lina, 0);
    s.observe(ill).max_mana.assert_eq(1263);

    // Break & Mute keep +25 INT intact.
    s.hero(lina).break_passives(2.s()).mute(2.s());
    s.advance(200.ms());
    s.observe(lina).max_mana.assert_eq(1263);
    s.advance(2.2.s());

    // Backpack removes +300 max mana immediately; wait > 5s then return for 6s mute.
    s.hero(lina)
        .move_item(ItemSlot::of::<1>(), ItemSlot::of::<6>());
    s.advance(5.5.s());
    s.observe(lina).max_mana.assert_eq(963);

    s.hero(lina)
        .move_item(ItemSlot::of::<6>(), ItemSlot::of::<1>());
    s.advance(2.s());
    s.observe(lina).max_mana.assert_eq(963);
    s.advance(4.5.s());
    s.observe(lina).max_mana.assert_eq(1263);

    // Non-shareable when given to ally Earthshaker (base max_mana 291 stays 291).
    s.hero(lina).put_item("item_mystic_staff", ally);
    s.advance(600.ms());
    s.observe(lina).max_mana.assert_eq(963);
    s.observe(ally).item("item_mystic_staff").has.assert_true();
    s.observe(ally).max_mana.assert_eq(291);

    // Drop removes from bag.
    s.hero(ally)
        .drop_item("item_mystic_staff", offset(ARENA_WEST, 0, 120));
    s.advance(600.ms());
    s.observe(ally).item("item_mystic_staff").has.assert_false();
}

#[test]
fn mystic_staff_universal_hero_gains_45_percent_of_int_as_damage() {
    // L1 Dazzle (Universal): base stats 19+20+23 = 62 -> 22 + floor(62*0.45) = 22 + 27 = 49.
    // +1 Mystic Staff (+25 INT -> sum 87): 22 + floor(87*0.45) = 22 + 39 = 61 (+12 dmg), +300 max_mana.
    let (mut s, [dazzle, _foe]) = TestServer::arena([
        Seat::rad(HeroId::DAZZLE),
        Seat::dire(HeroId::EARTHSHAKER).east(500),
    ])
    .passive()
    .build();

    s.observe(dazzle).attack_damage.assert_eq(49);
    s.observe(dazzle).max_mana.assert_eq(351);

    s.hero(dazzle).item("item_mystic_staff");
    s.advance(100.ms());
    s.observe(dazzle).max_mana.assert_eq(651);
    s.observe(dazzle).attack_damage.assert_eq(61);
}
