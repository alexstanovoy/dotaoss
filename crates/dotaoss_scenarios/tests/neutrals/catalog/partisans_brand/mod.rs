//! Comprehensive Dota 7.42a (`build 7029`) oracle-verified parity tests for Partisan's Brand
//! (`item_partisans_brand`, Tier 2 `pool_d` neutral artifact).

mod legacy_non_vscript;

use dotaoss_proto::{AbilityId as Ab, HeroId};
use dotaoss_scenarios::Build as _;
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

#[test]
fn partisans_brand_stacks_additively_with_yasha_and_kaya_excludes_creeps_and_amps_self_and_pure() {
    // Verified on live Dota 7029:
    // 1. Partisan's Brand (+7%) stacks ADDITIVELY with Yasha & Kaya (+10%) -> +17%:
    //    Dagon 5 (800 raw vs 27% MR Sven) = 800 * 1.17 * 0.73 = 683.28 -> 684 (not 688 mult).
    // 2. Enemy lane creep (not player-controlled) gets 0% from Partisan's Brand:
    //    Dagon 1 (400 raw, 0% MR) = 440 with YnK +10% only (not 468).
    // 3. Centaur Double Edge with Partisan's Brand amplifies BOTH enemy hero (357) and self (352).
    // 4. Pure spell damage (QoP Sonic Wave R1) is amplified by +7% (350 vs 336 bare).
    let (mut s, [lina_ynk, cent, qop, foe]) = TestServer::arena([
        Seat::rad(HeroId::LINA)
            .level(1)
            .at(ARENA_WEST)
            .item("item_dagon_5")
            .item("item_dagon")
            .item("item_yasha_and_kaya")
            .neutral(2, "item_partisans_brand", None),
        Seat::rad(HeroId::CENTAUR)
            .level(7)
            .at(dotaoss_testkit::arena_offset(0, 220))
            .learn(Ab::DOUBLE_EDGE, 4)
            .item("item_heart")
            .neutral(2, "item_partisans_brand", None),
        Seat::rad(HeroId::QUEEN_OF_PAIN)
            .level(6)
            .at(dotaoss_testkit::arena_offset(0, -220))
            .learn(Ab::SONIC_WAVE, 1)
            .neutral(2, "item_partisans_brand", None),
        Seat::dire(HeroId::SVEN)
            .east(300)
            .item("item_heart")
            .item("item_heart")
            .item("item_heart"),
    ])
    .passive()
    .build();
    let creep = s.spawn_demo_melee_creep(lina_ynk, dotaoss_proto::Team::Dire, arena_east(180));
    s.advance(100.ms());
    s.unit(creep).hold();

    // 1. Dagon 5 (800 raw) on Sven (27% MR -> 584 bare): additive +17% = 684.
    let m_dag = s.checkpoint();
    s.hero(lina_ynk)
        .use_item_on("item_dagon_5", foe)
        .until_cast();
    s.advance(100.ms());
    s.observe_damage_since(m_dag, foe)
        .by_item("item_dagon_5")
        .assert_in(Interval::data(
            "Dagon 5 + YnK (+10%) + Partisan's Brand (+7%) additive = 684",
            682..=686,
        ));

    // 2. Dagon 1 (400 raw) on enemy lane creep (550 HP, 0% MR): only YnK +10% = 440 (no PB +7%!).
    s.hero(lina_ynk).refresh_hero(true, true);
    let m_cr = s.checkpoint();
    s.hero(lina_ynk)
        .use_item_on("item_dagon", creep)
        .until_cast();
    s.advance(100.ms());
    s.observe_damage_since(m_cr, creep)
        .by_item("item_dagon")
        .assert_in(Interval::data(
            "Lane creep gets YnK +10% only (440, no PB +7%)",
            438..=442,
        ));

    // 3. Centaur Double Edge R4: both enemy hero (357) and self-damage (352) receive +7% PB.
    s.hero(foe)
        .at(dotaoss_testkit::arena_offset(120, 220))
        .hold();
    s.advance(100.ms());
    let m_de = s.checkpoint();
    s.hero(cent).cast_on(Ab::DOUBLE_EDGE, foe).until_cast();
    s.advance(150.ms());
    s.observe_damage_since(m_de, foe)
        .by_ability(Ab::DOUBLE_EDGE)
        .assert_in(Interval::data(
            "Double Edge enemy dmg amplified by +7% PB = 357",
            354..=360,
        ));
    s.observe_damage_since(m_de, cent)
        .by_ability(Ab::DOUBLE_EDGE)
        .assert_in(Interval::data(
            "Double Edge self dmg amplified by +7% PB = 352",
            349..=355,
        ));

    // 4. Pure damage (QoP Sonic Wave R1 = 350 with +7% PB).
    s.hero(foe)
        .at(dotaoss_testkit::arena_offset(300, -220))
        .hold()
        .refresh_hero(true, true);
    s.advance(100.ms());
    let m_sw = s.checkpoint();
    s.hero(qop)
        .cast_on(Ab::SONIC_WAVE, dotaoss_testkit::arena_offset(300, -220))
        .until_cast();
    s.advance(2.2.s());
    s.observe_damage_since(m_sw, foe)
        .by_ability(Ab::SONIC_WAVE)
        .assert_in(Interval::data(
            "Sonic Wave Pure damage with +7% PB = 350",
            348..=356,
        ));
}

#[test]
fn partisans_brand_still_amplifies_dot_while_holder_is_muted() {
    // Verified on live Dota 7029: Shadow Strike R4 DoT (100 raw * 0.73 = 73 bare; * 1.07 = 78.1 -> 79)
    // still receives Partisan's Brand +7% while holder is Muted.
    let (mut s, [qop, foe]) = TestServer::arena([
        Seat::rad(HeroId::QUEEN_OF_PAIN)
            .level(7)
            .learn(Ab::SHADOW_STRIKE, 4)
            .neutral(2, "item_partisans_brand", None),
        Seat::dire(HeroId::SVEN)
            .east(300)
            .item("item_heart")
            .item("item_heart"),
    ])
    .passive()
    .build();
    s.advance(100.ms());

    s.hero(qop).cast_on(Ab::SHADOW_STRIKE, foe).until_cast();
    s.advance(1.5.s());
    s.hero(qop).mute(3.s());
    let m_dot = s.checkpoint();
    s.advance(2.2.s());
    s.observe_damage_since(m_dot, foe)
        .by_ability(Ab::SHADOW_STRIKE)
        .assert_in(Interval::data(
            "Shadow Strike 3s DoT while holder is Muted = 79",
            77..=81,
        ));
}
