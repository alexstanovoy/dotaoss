//! Comprehensive Dota 7.42a (`build 7029`) oracle-verified parity tests for Partisan's Brand
//! (`item_partisans_brand`, Tier 2 `pool_d` neutral artifact).

mod legacy_non_vscript;

use dotaoss_proto::{AbilityId as Ab, HeroId};
use dotaoss_testkit::{ARENA_WEST, DurationExt, Interval, Seat, TestServer, arena_east};

/// Partisan's Brand (`item_partisans_brand`, T2 artifact):
/// - Passive `+7%` spell damage (both hero abilities AND active items like Dagon!) against
///   player-controlled targets (enemy heroes, enemy illusions).
/// - Does NOT amplify auto-attack physical damage!
#[test]
fn partisans_brand_amplifies_hero_spell_and_item_damage_on_heroes_and_not_auto_attacks() {
    let (mut s, [lina_pb, lina_ctrl, foe]) = TestServer::arena([
        Seat::rad(HeroId::LINA)
            .level(6)
            .at(ARENA_WEST)
            .skills(&[(Ab::LAGUNA_BLADE, 1)])
            .item("item_dagon")
            .neutral(
                2,
                "item_partisans_brand",
                Some(dotaoss_core::item_by_key("item_enhancement_brawny").unwrap()),
            ),
        Seat::rad(HeroId::LINA)
            .level(6)
            .at(arena_east(120))
            .skills(&[(Ab::LAGUNA_BLADE, 1)])
            .item("item_dagon"),
        Seat::dire(HeroId::LION)
            .level(1)
            .at(arena_east(400))
            .item("item_heart")
            .item("item_heart")
            .item("item_heart"),
    ])
    .passive()
    .build();

    // 1. Control without Partisan's Brand:
    //    Dagon 1 (400 Magical) on L1 Lion (27.375% MR) = 400 * 0.72625 = 290.5 -> 290..=291.
    //    Laguna Blade R1 instant (360 Magical with Slow Burn innate) = 360 * 0.72625 = 261.45 -> 261..=262.
    let m_ctrl_d = s.checkpoint();
    s.hero(lina_ctrl)
        .use_item_on("item_dagon", foe)
        .until_cast();
    s.advance(100.ms());
    s.observe_damage_since(m_ctrl_d, foe)
        .by_item("item_dagon")
        .assert_in(Interval::data(
            "Control Dagon 1 without Partisan's Brand = 290.5",
            290..=291,
        ));

    let m_ctrl_l = s.checkpoint();
    s.hero(lina_ctrl)
        .cast_on(Ab::LAGUNA_BLADE, foe)
        .until_cast();
    s.advance(400.ms());
    s.observe_damage_since(m_ctrl_l, foe)
        .by_ability(Ab::LAGUNA_BLADE)
        .assert_in(Interval::data(
            "Control Laguna Blade instant without Partisan's Brand = 261.5",
            260..=263,
        ));

    // 2. With Partisan's Brand (+7% spell damage vs enemy hero!):
    //    Dagon 1: 400 * 1.07 * 0.72625 = 310.8 -> 310..=312!
    //    Laguna Blade instant: 360 * 1.07 * 0.72625 = 279.8 -> 279..=281!
    s.advance(3.2.s()); // wait for Slow Burn DoT to finish cleanly
    s.hero(foe).refresh_hero(true, true);
    let m_pb_d = s.checkpoint();
    s.hero(lina_pb).use_item_on("item_dagon", foe).until_cast();
    s.advance(100.ms());
    s.observe_damage_since(m_pb_d, foe)
        .by_item("item_dagon")
        .assert_in(Interval::data(
            "Partisan's Brand +7% Dagon 1 = 310.8",
            310..=312,
        ));

    let m_pb_l = s.checkpoint();
    s.hero(lina_pb).cast_on(Ab::LAGUNA_BLADE, foe).until_cast();
    s.advance(400.ms());
    s.observe_damage_since(m_pb_l, foe)
        .by_ability(Ab::LAGUNA_BLADE)
        .assert_in(Interval::data(
            "Partisan's Brand +7% Laguna Blade instant = 279.8",
            278..=282,
        ));

    // 3. Auto-attack is NOT amplified by Partisan's Brand!
    //    L6 Lina (75..83 raw dmg) * 0.8475 (Lion 3.0 armor) = 63..71 (NOT +7%!).
    s.advance(4.8.s()); // wait past 4.0s Slow Burn expiry
    s.hero(foe).refresh_hero(true, true);
    let m_atk = s.checkpoint();
    s.hero(lina_pb).attack(foe).until_hit_on(foe);
    s.hero(lina_pb).stop();
    s.observe_damage_since(m_atk, foe)
        .total()
        .assert_in(Interval::data(
            "Auto-attack NOT amplified by Partisan's Brand (75..83 * 0.8475 = 63..71)",
            62..=72,
        ));
}
