//! Comprehensive Dota 7.42a (`build 7029`) parity tests for Oblivion Staff (`item_oblivion_staff`).
//!
//! Covers: exact passive stats (+10 INT, +35 AS, +1.25 flat mana regen), mana regen timeline vs
//! control, attack-speed cadence delta, 0g auto-combine from Blitz Knuckles + Robe of the Magi +
//! Sage's Mask, stacking copies, backpack + 6 s mute CD, drop, ally non-shareable mute, Break/Mute
//! invariance, and Manta illusion inheritance.

mod legacy_non_vscript;

use dotaoss_proto::{HeroId, ItemId, ItemSlot};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{ARENA_WEST, DurationExt, Interval, Seat, TestServer, offset};

#[test]
fn oblivion_staff_grants_int_mana_regen_and_stacks_additively() {
    // L1 Lina (INT 28 -> max_mana 411, dmg 53, base mana_regen 1.4/s).
    // +1 Oblivion Staff (+10 INT, +35 AS, +1.25 flat mana regen):
    //   max_mana = 531 (+120), dmg = 63 (+10), mana_regen = 1.4 + 0.5 + 1.25 = 3.15/s.
    // +2 Oblivion Staves: max_mana = 651, dmg = 73.
    let (mut s, [lina_ctrl, lina_obv]) = TestServer::arena([
        Seat::rad(HeroId::LINA),
        Seat::dire(HeroId::LINA)
            .east(500)
            .item("item_oblivion_staff"),
    ])
    .passive()
    .build();

    s.observe(lina_obv).max_mana.assert_eq(531);
    s.observe(lina_obv).attack_damage.assert_eq(63);

    // Measure mana regen over 10 s from 100 mana: control +14 -> 114; Oblivion +31.5 -> 131..132.
    s.hero(lina_ctrl).set_vitals(None, Some(100));
    s.hero(lina_obv).set_vitals(None, Some(100));
    s.advance(10.s());
    s.observe(lina_ctrl)
        .mana
        .assert_in(Interval::data("100 + 10s * 1.4/s = 114", 113..=115));
    s.observe(lina_obv)
        .mana
        .assert_in(Interval::data("100 + 10s * 3.15/s = 131.5", 131..=132));

    // Add 2nd Oblivion Staff -> stacks additively.
    s.hero(lina_obv).item("item_oblivion_staff");
    s.advance(100.ms());
    s.observe(lina_obv).max_mana.assert_eq(651);
    s.observe(lina_obv).attack_damage.assert_eq(73);
}

#[test]
fn oblivion_staff_increases_attack_speed_cadence_and_non_int_damage_unchanged() {
    // Hit ranged L1 Lina (3.5 armor, 0.82645 mult, zero innate damage block).
    // L1 Earthshaker (STR, BAT 1.7, base AS 100, AGI 12 -> 112 IAS -> 1.518s/hit, 51..61 raw)
    // vs +1 Oblivion Staff (+35 AS -> 147 IAS -> 1.156s/hit, +0 damage on STR hero).
    // Over 4.1s window:
    // - Control Shaker: hits at ~0.42s, ~1.94s, ~3.45s -> 3 hits -> 126..153 dmg.
    // - Oblivion Shaker: hits at ~0.32s, ~1.47s, ~2.63s, ~3.79s -> 4 hits -> 168..204 dmg.
    let (mut s, [es_ctrl, es_obv, target_a, target_b]) = TestServer::arena([
        Seat::rad(HeroId::EARTHSHAKER).held().no_auto_attack(),
        Seat::rad(HeroId::EARTHSHAKER)
            .offset(0, 260)
            .item("item_oblivion_staff")
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LINA)
            .east(120)
            .item(ItemId::VITALITY_BOOSTER)
            .item(ItemId::VITALITY_BOOSTER)
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LINA)
            .offset(120, 260)
            .item(ItemId::VITALITY_BOOSTER)
            .item(ItemId::VITALITY_BOOSTER)
            .held()
            .no_auto_attack(),
    ])
    .build();

    s.observe(es_obv).attack_damage.assert_eq(56);
    s.observe(es_obv).max_mana.assert_eq(411);

    let mark = s.checkpoint();
    s.hero(es_ctrl).attack(target_a);
    s.hero(es_obv).attack(target_b);
    s.advance(4.1.s());
    s.hero(es_ctrl).stop();
    s.hero(es_obv).stop();

    s.observe_damage_since(mark, target_a)
        .by_attack()
        .assert_in(Interval::data(
            "3 control Shaker hits on L1 Lina",
            125..=155,
        ));
    s.observe_damage_since(mark, target_b)
        .by_attack()
        .assert_in(Interval::data(
            "4 Oblivion Staff Shaker hits (+35 AS) on L1 Lina",
            168..=205,
        ));
}

#[test]
fn oblivion_staff_auto_combines_with_zero_gold_recipe() {
    let (mut s, [lina, _foe]) = TestServer::arena([
        Seat::rad(HeroId::LINA),
        Seat::dire(HeroId::EARTHSHAKER).east(500),
    ])
    .passive()
    .build();

    s.hero(lina).item("item_blitz_knuckles").item("item_robe");
    s.advance(100.ms());
    s.observe(lina)
        .item("item_oblivion_staff")
        .has
        .assert_false();
    s.observe(lina).max_mana.assert_eq(483);

    // Adding Sage's Mask auto-combines into Oblivion Staff (+10 INT -> 531 max mana).
    s.hero(lina).item("item_sobi_mask");
    s.advance(100.ms());
    s.observe(lina)
        .item("item_oblivion_staff")
        .has
        .assert_true();
    s.observe(lina)
        .item("item_blitz_knuckles")
        .has
        .assert_false();
    s.observe(lina).item("item_robe").has.assert_false();
    s.observe(lina).item("item_sobi_mask").has.assert_false();
    s.observe(lina).max_mana.assert_eq(531);
    s.observe(lina).attack_damage.assert_eq(63);
}

#[test]
fn oblivion_staff_backpack_drop_ally_mute_break_and_illusion_inheritance() {
    let (mut s, [lina, ally, _foe]) = TestServer::arena([
        Seat::rad(HeroId::LINA)
            .level(10)
            .item(ItemId::MANTA)
            .item("item_oblivion_staff"),
        Seat::rad(HeroId::EARTHSHAKER).offset(0, 120),
        Seat::dire(HeroId::SNIPER).east(700),
    ])
    .passive()
    .build();

    // L10 Lina: INT 64 (+10 Manta +10 Oblivion = 84 -> max_mana = 75 + 84*12 = 1083).
    s.observe(lina).max_mana.assert_eq(1083);

    // Manta illusion inherits +10 INT (max_mana = 1083).
    s.hero(lina).use_item(ItemId::MANTA).until_cast();
    s.advance(300.ms());
    let ill = s.illusion(lina, 0);
    s.observe(ill).max_mana.assert_eq(1083);

    // Break & Mute do not disable Oblivion Staff.
    s.hero(lina).break_passives(2.s()).mute(2.s());
    s.advance(200.ms());
    s.observe(lina).max_mana.assert_eq(1083);
    s.advance(2.2.s());

    // Backpack removes +120 mana; wait > 5s then return for 6s mute.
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
    s.hero(lina).put_item("item_oblivion_staff", ally);
    s.advance(600.ms());
    s.observe(lina).max_mana.assert_eq(963);
    s.observe(ally)
        .item("item_oblivion_staff")
        .has
        .assert_true();
    s.observe(ally).max_mana.assert_eq(291);

    s.hero(ally)
        .drop_item("item_oblivion_staff", offset(ARENA_WEST, 0, 120));
    s.advance(600.ms());
    s.observe(ally)
        .item("item_oblivion_staff")
        .has
        .assert_false();
}

#[test]
fn oblivion_staff_universal_damage_and_manta_illusion_inherits_mana_regen() {
    // L1 Dazzle (Universal): base stats 19+20+23 = 62 -> +Manta(46) +Oblivion(10) = 118 -> avg dmg 75.
    // Hero and Manta illusion both regenerate 0.3 base + 43*0.05 (2.15) + 1.25 flat = 3.70/s (+37 over 10s).
    let (mut s, [dazzle, _foe]) = TestServer::arena([
        Seat::rad(HeroId::DAZZLE)
            .item(ItemId::MANTA)
            .item("item_oblivion_staff"),
        Seat::dire(HeroId::EARTHSHAKER).east(600),
    ])
    .passive()
    .build();

    s.observe(dazzle).attack_damage.assert_eq(75);
    s.hero(dazzle).use_item(ItemId::MANTA).until_cast();
    s.advance(200.ms());
    let ill = s.illusion(dazzle, 0);
    s.hero(dazzle).set_vitals(None, Some(100));
    s.unit(ill).set_vitals(None, Some(100));
    s.advance(10.s());
    s.observe(dazzle).mana.assert_in(Interval::data(
        "Hero 3.70/s mana regen over 10s (136..137)",
        135..=138,
    ));
    s.observe(ill).mana.assert_in(Interval::data(
        "Manta illusion inherits Oblivion Staff mana regen (137)",
        135..=138,
    ));
}
