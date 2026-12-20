//! Comprehensive Dota 7.42a (`build 7029`) parity tests for Enchanter's Bauble
//! (`item_enchanters_bauble`, Tier 3).

mod legacy_non_vscript;

use dotaoss_proto::{Fixed, HeroId};
use dotaoss_testkit::{ARENA_WEST, DurationExt, Interval, Seat, TestServer, item};

const fn fx(n: i32) -> Fixed {
    Fixed::from_int(n)
}

#[test]
fn enchanters_bauble_amplifies_quickened_brawny_and_tough_enchantments() {
    // Enchanter's Bauble (`item_enchanters_bauble`, Tier 3):
    //   Passive: amplifies equipped neutral enchantment bonuses by `enchantment_bonus_base = +10%`
    //   (plus `+35%` per recraft step via `enchantment_bonus_growth`).
    // Verify exact amplified values across 3 distinct T3 enchantments against same-tier controls!
    //   1. Quickened T3 (+30 MS, +200 mana):
    //      Control:  290 + 30 = 320 MS,  303 + 200 = 503 mana.
    //      Bauble:   290 + 33 = 323 MS,  303 + 220 = 523 mana.
    //   2. Brawny T3 (+230 HP, +8 HP/s):
    //      Control:  560 + 230 = 790 HP.
    //      Bauble:   560 + 253 = 813 HP (+10% of 230 = 253), regen 2.3 + 8.8 = 11.1/s!
    //   3. Tough T3 (+7 armor):
    //      Control:  3.0 + 7.0 = 10.0 armor.
    //      Bauble:   3.0 + 7.7 = 10.7 armor!
    let (mut s, [q_bauble, q_ctrl, b_bauble, t_bauble]) = TestServer::arena([
        Seat::rad(HeroId::LION).level(1).at(ARENA_WEST).neutral(
            3,
            "item_enchanters_bauble",
            Some(item("item_enhancement_quickened")),
        ),
        Seat::rad(HeroId::LION).level(1).east(200).neutral(
            3,
            "item_dandelion_amulet",
            Some(item("item_enhancement_quickened")),
        ),
        Seat::rad(HeroId::LION).level(1).east(400).neutral(
            3,
            "item_enchanters_bauble",
            Some(item("item_enhancement_brawny")),
        ),
        Seat::dire(HeroId::LION).level(1).east(600).neutral(
            3,
            "item_enchanters_bauble",
            Some(item("item_enhancement_tough")),
        ),
    ])
    .passive()
    .build();

    // 1. Quickened T3 control vs Enchanter's Bauble (+10%).
    s.observe(q_ctrl).move_speed.assert_eq(fx(320));
    s.observe(q_ctrl).max_mana.assert_eq(503);
    s.observe(q_bauble).move_speed.assert_eq(fx(323));
    s.observe(q_bauble).max_mana.assert_eq(523);

    // 2. Brawny T3 + Enchanter's Bauble (+10%): +253 HP (560 + 253 = 813) and +8.8 HP/s (total 11.1/s -> +55.5 over 5s).
    s.observe(b_bauble).max_hp.assert_eq(813);
    s.set_hp(b_bauble, 200);
    s.advance(5.s());
    s.observe(b_bauble).hp.assert_in(Interval::data(
        "Brawny T3 + Enchanter's Bauble HP regen: (2.3 + 8.8) * 5s from 200 = 255.5",
        254..=257,
    ));

    // 3. Tough T3 (+7 armor) + Enchanter's Bauble (+10% -> +7.7 armor -> 10.7 total)!
    s.observe(t_bauble).armor.assert_in(Interval::data(
        "Tough T3 (+7 armor) * 1.10 = +7.7 -> Lion 3.0 + 7.7 = 10.7 armor",
        Fixed::from_ratio(1068, 100)..=Fixed::from_ratio(1072, 100),
    ));
}

#[test]
#[ignore = "pv3 RED: Manta illusion inherits Enchanter's Bauble +10% enchantment amp on live Dota 7.42a (Quickened T3 max_mana=643), while dotaoss gear.rs excludes illusions from ENCHANTERS_BAUBLE (max_mana=623)"]
fn enchanters_bauble_manta_illusion_inherits_amplified_enchantment_stats() {
    // Live Dota 7.42a (`7029`): Manta illusion of Lion carrying Enchanter's Bauble + Quickened T3
    // (+200 mana * 1.10 = +220) inherits the full amplified mana bonus:
    //   Lion (303) + Manta (+10 INT = 120) + Quickened*1.10 (220) = 643 max_mana!
    // Control: real hero has 643 max_mana in both engines; `dotaoss` (`gear.rs` `!illusion`) gives
    // the illusion only unamplified +200 -> 623 max_mana!
    let (mut s, [lion, _foe]) = TestServer::arena([
        Seat::rad(HeroId::LION)
            .level(1)
            .at(ARENA_WEST)
            .item("item_manta")
            .neutral(
                3,
                "item_enchanters_bauble",
                Some(item("item_enhancement_quickened")),
            ),
        Seat::dire(HeroId::LION).level(1).east(900),
    ])
    .passive()
    .build();

    // Control: real hero has amplified max_mana 643 in both engines.
    s.observe(lion).max_mana.assert_eq(643);

    s.hero(lion).use_item("item_manta").until_cast();
    s.advance(300.ms());
    let ill = s.illusion(lion, 0);
    s.observe(ill).max_mana.assert_eq(643);
}
