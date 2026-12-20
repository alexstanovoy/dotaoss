//! Dota 7.42a (`build 7029`) parity tests for Mystical enchantment (`item_enhancement_mystical`,
//! Tier 1 L1 / Tier 2 L2 / Tier 3 L3).

use dotaoss_proto::{AbilityId as Ab, DamageKind, HeroId, ItemId};
use dotaoss_testkit::{DurationExt, Interval, Seat, TestServer, item};

mod legacy_non_vscript;

#[test]
fn enhancement_mystical_all_three_tiers_mana_regen_magic_resist_and_l3_15pct_mana_cost_cut() {
    // Mystical enchantment (`item_enhancement_mystical`, INT & Universal in crafting pools):
    // - L1 (Tier 1): +0.8 mana regen, 0% MR, 0% mana cost cut
    // - L2 (Tier 2): +2.0 mana regen, +12% MR (multiplicative), 0% mana cost cut
    // - L3 (Tier 3): +3.2 mana regen, +15% MR (multiplicative), 15% mana cost reduction (spells & items!)
    let (mut s, [ctrl, m1, m2, m3, foe]) = TestServer::arena([
        Seat::rad(HeroId::LION)
            .level(6)
            .skills(&[(Ab::FINGER_OF_DEATH, 1)])
            .item(ItemId::HEART),
        Seat::rad(HeroId::LION)
            .level(6)
            .east(120)
            .skills(&[(Ab::FINGER_OF_DEATH, 1)])
            .item(ItemId::HEART)
            .neutral(
                1,
                "item_dormant_curio",
                Some(item("item_enhancement_mystical")),
            ),
        Seat::rad(HeroId::LION)
            .level(6)
            .east(240)
            .skills(&[(Ab::FINGER_OF_DEATH, 1)])
            .item(ItemId::HEART)
            .neutral(2, "item_brick", Some(item("item_enhancement_mystical"))),
        Seat::rad(HeroId::LION)
            .level(6)
            .east(360)
            .skills(&[(Ab::FINGER_OF_DEATH, 1)])
            .item(ItemId::HEART)
            .item("item_orchid")
            .neutral(
                3,
                "item_idol_of_screeauk",
                Some(item("item_enhancement_mystical")),
            ),
        Seat::dire(HeroId::EARTHSHAKER)
            .level(1)
            .east(700)
            .items([ItemId::HEART; 2]),
    ])
    .passive()
    .build();

    // 1. Multiplicative Magic Resistance across all 3 tiers (L6 Lion INT = 19 + 5*3.5 = 36.5 -> base MR = 29.5625%):
    //    - ctrl / m1 (0% MR): 1000 * 0.704375 = 704.38 -> 704..=705
    //    - m2 (+12% MR):      1000 * 0.704375 * 0.88 = 619.85 -> 619..=620
    //    - m3 (+12 INT Orchid -> 48.5 INT -> base MR 31.0625%, +15% MR): 1000 * 0.689375 * 0.85 = 585.97 -> 585..=587!
    let mc = s.checkpoint();
    s.hero(foe).hit(ctrl, 1000, DamageKind::Magical);
    s.observe_damage_since(mc, ctrl)
        .total()
        .assert_in(Interval::data(
            "Control L6 Lion 1000 Magic = 704.4",
            704..=705,
        ));

    let mm1 = s.checkpoint();
    s.hero(foe).hit(m1, 1000, DamageKind::Magical);
    s.observe_damage_since(mm1, m1)
        .total()
        .assert_in(Interval::data(
            "Mystical L1 (T1) 0% MR: 1000 Magic = 704.4",
            704..=705,
        ));

    let mm2 = s.checkpoint();
    s.hero(foe).hit(m2, 1000, DamageKind::Magical);
    s.observe_damage_since(mm2, m2)
        .total()
        .assert_in(Interval::data(
            "Mystical L2 (T2) +12% MR: 1000 Magic = 619.9",
            619..=621,
        ));

    let mm3 = s.checkpoint();
    s.hero(foe).hit(m3, 1000, DamageKind::Magical);
    s.observe_damage_since(mm3, m3)
        .total()
        .assert_in(Interval::data(
            "Mystical L3 (T3) +15% MR (with Orchid +12 INT): 1000 Magic = 586.0",
            585..=587,
        ));

    // 2. Mana regen over 10s (+0.8 L1, +2.0 L2, +3.2 L3):
    //    L6 Lion base mana regen = 36.5 * 0.05 = 1.825/s -> +18.25 over 10s!
    //    ctrl: 100 + 18.25 = 118.25; m1: +26.25 = 126.25; m2: +38.25 = 138.25;
    //    m3 (+Orchid +12 INT = +0.6 & +2.5 flat = +3.1, +3.2 Mystical = 8.125/s -> +81.25 = 181.25)!
    s.set_mana(ctrl, 100);
    s.set_mana(m1, 100);
    s.set_mana(m2, 100);
    s.set_mana(m3, 100);
    s.advance(10.s());
    s.observe(ctrl).mana.assert_in(Interval::data(
        "Control L6 Lion 10s mana regen (118.25)",
        117..=120,
    ));
    s.observe(m1).mana.assert_in(Interval::data(
        "Mystical L1 (+0.8/s) 10s mana regen (126.25)",
        125..=128,
    ));
    s.observe(m2).mana.assert_in(Interval::data(
        "Mystical L2 (+2.0/s) 10s mana regen (138.25)",
        137..=140,
    ));
    s.observe(m3).mana.assert_in(Interval::data(
        "Mystical L3 (+3.2/s) + Orchid 10s mana regen (181.25)",
        180..=183,
    ));

    // 3. L3 15% mana cost reduction (0% at L2, 15% at L3 on BOTH spells AND items!):
    //    Finger of Death L1 costs 200 mana -> m2 pays 200 (400 -> 200), m3 pays 170 (400 -> 230)!
    //    Orchid costs 125 mana -> m3 pays 125 * 0.85 = 106.25 (~106 mana)!
    s.set_mana(m2, 400);
    s.hero(m2)
        .cast_on(Ab::FINGER_OF_DEATH, foe)
        .until_damage_on(foe);
    s.observe(m2).mana.assert_in(Interval::data(
        "Mystical L2 pays full 200 Finger mana (400 -> 200)",
        200..=204,
    ));

    s.set_mana(m3, 400);
    s.hero(m3)
        .cast_on(Ab::FINGER_OF_DEATH, foe)
        .until_damage_on(foe);
    s.observe(m3).mana.assert_in(Interval::data(
        "Mystical L3 15% mana cost cut: Finger costs 170 (400 -> 230)",
        230..=236,
    ));

    s.set_mana(m3, 400);
    s.hero(m3).use_item_on("item_orchid", foe).until_cast();
    s.observe(m3).mana.assert_in(Interval::data(
        "Mystical L3 15% mana cost cut on items: Orchid costs 106 (400 -> 294)",
        293..=296,
    ));

    // 4. Mute & Break preserve Mystical MR!
    s.hero(m3)
        .refresh_hero(false, true)
        .mute(2.s())
        .break_passives(2.s());
    s.advance(100.ms());
    let mmb = s.checkpoint();
    s.hero(foe).hit(m3, 1000, DamageKind::Magical);
    s.observe_damage_since(mmb, m3)
        .total()
        .assert_in(Interval::data(
            "Mute+Break preserve Mystical L3 +15% MR",
            585..=587,
        ));
}
