//! Tidehunter Gush (Q) ranks, talents, Basic dispel, Linken's/Lotus, Blink disjoint,
//! Scepter ground wave + Gleipnir AoE, and BKB mid-flight scenarios (build 7029).

use dotaoss_proto::{AbilityId as Ab, EffectId as Ef, HeroId, ItemId, TalentSlot};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{DurationExt, Interval, Seat, TestServer, arena_east, arena_offset};

use super::fx;

#[test]
fn tidehunter_gush_ranks_talents_dispel_linkens_lotus_disjoint_and_scepter_wave() {
    // Build 7029 Gush:
    //   damage = 100 / 160 / 220 / 280 (+90 L15R -> 370) Magical,
    //   slow = -40% (-20% L10L -> -60%), armor = -3/-4/-5/-6 (-4 L20L -> -10),
    //   duration = 4.0s, CD = 12s (Scepter = 7s), Basic dispellable.
    //   Unit-target: Linken's blocks on impact, Lotus reflects, Blink disjoints.
    //   Scepter: ground-targeted line wave (aoe 260, +60 Gleipnir = 320), hits multiple heroes,
    //   does NOT reflect off Lotus Orb, 7s CD!
    let (mut s, [tide, foe, side_foe]) = TestServer::arena([
        Seat::rad(HeroId::TIDEHUNTER)
            .level(20)
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION)
            .east(450)
            .level(1)
            .items([
                "item_sphere",
                "item_lotus_orb",
                "item_blink",
                "item_heart",
                "item_heart",
            ])
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION)
            .offset(500, 310)
            .level(1)
            .items([ItemId::HEART, ItemId::HEART])
            .held()
            .no_auto_attack(),
    ])
    .build();

    // 1. Linken's Sphere blocks unit-target Gush R1 on impact (0 dmg, no Gush debuff).
    s.hero(tide).learn(Ab::GUSH, 1);
    let m_lk = s.checkpoint();
    s.hero(tide).cast_on(Ab::GUSH, foe).until_cast();
    s.advance(400.ms());
    s.observe_damage_since(m_lk, foe)
        .by_ability(Ab::GUSH)
        .assert_eq(0);
    s.observe(foe)
        .has_effect(Ef::TIDEHUNTER_GUSH)
        .assert_false();

    // 2. Rank sweep R1..R4 (Linken's on CD): exact damage (71/113/156/198 vs Lion+Linken's+Lotus) & armor (-3/-4/-5/-6).
    for (rank, exp_dmg, armor_drop) in [(1, 71, 3), (2, 113, 4), (3, 156, 5), (4, 198, 6)] {
        if rank > 1 {
            s.hero(tide).learn(Ab::GUSH, 1);
        }
        s.hero(tide).refresh_hero(true, true);
        s.hero(foe).dispel(false, false);
        let m = s.checkpoint();
        s.hero(tide)
            .cast_on(Ab::GUSH, foe)
            .until_effect(foe, Ef::TIDEHUNTER_GUSH);
        s.observe(tide)
            .ability(Ab::GUSH)
            .cooldown
            .assert_in(Interval::data("Gush 12s CD", 11.0.s()..=12.0.s()));
        s.observe_damage_since(m, foe)
            .by_ability(Ab::GUSH)
            .assert_in(Interval::data(
                "Gush Magical dmg vs L1 Lion (+Linken's/Lotus)",
                (exp_dmg - 4)..=(exp_dmg + 4),
            ));
        // L1 Lion (3.0) + Linken's (+16 AGI -> 2.667) + Lotus (+10.0) = 15.833 (95/6) minus armor_drop!
        let exp_arm_num = 95 - armor_drop * 6;
        s.observe(foe).armor.assert_in(Interval::data(
            "Gush armor reduction",
            dotaoss_proto::Fixed::from_ratio(exp_arm_num - 1, 6)
                ..=dotaoss_proto::Fixed::from_ratio(exp_arm_num + 1, 6),
        ));
        s.observe(foe).move_speed.assert_eq(fx(174)); // 290 * 0.60 = 174
    }

    // Basic dispel removes Gush debuff and restores MS & armor.
    s.hero(foe).dispel(false, false);
    s.observe(foe)
        .has_effect(Ef::TIDEHUNTER_GUSH)
        .assert_false();
    s.observe(foe).move_speed.assert_eq(fx(290));

    // 3. Learn L10L (-20% slow -> -60% = 116 MS), L15R (+90 dmg -> 370 -> ~269), L20L (-4 armor -> -10)
    //    and cast onto Lotus'd foe: foe takes ~269 + -60% slow (116 MS), Lotus reflects Gush onto Tide!
    s.hero(tide)
        .talent(TalentSlot::of::<0>())
        .talent(TalentSlot::of::<3>())
        .talent(TalentSlot::of::<4>())
        .refresh_hero(true, true);
    s.hero(foe).use_item_on("item_lotus_orb", foe).until_cast();
    let m_t = s.checkpoint();
    s.hero(tide)
        .cast_on(Ab::GUSH, foe)
        .until_effect(foe, Ef::TIDEHUNTER_GUSH);
    s.advance(400.ms());
    s.observe_damage_since(m_t, foe)
        .by_ability(Ab::GUSH)
        .assert_in(Interval::data(
            "R4 + L15R Gush 370 Magical (~262 vs Lion+Linken's)",
            255..=272,
        ));
    s.observe(foe).move_speed.assert_eq(fx(116)); // 290 * 0.40 = 116
    s.observe(tide)
        .has_effect(Ef::TIDEHUNTER_GUSH)
        .assert_true();

    // 4. Blink Dagger disjoints unit-target Gush (wait 6.2s for Lotus Orb & Blink damage-CD to clear,
    //    cast from 650u so Gush at 2500 u/s takes 260ms, and Blink immediately after cast!).
    s.advance(6.2.s());
    s.hero(tide).dispel(false, false).refresh_hero(true, true);
    s.hero(foe).at(arena_east(650)).stop().dispel(false, false);
    let m_dj = s.checkpoint();
    s.hero(tide).cast_on(Ab::GUSH, foe).until_cast();
    s.hero(foe)
        .use_item_on(ItemId::BLINK_DAGGER, arena_east(-300))
        .until_cast();
    s.advance(600.ms());
    s.observe_damage_since(m_dj, foe)
        .by_ability(Ab::GUSH)
        .assert_eq(0);
    s.observe(foe)
        .has_effect(Ef::TIDEHUNTER_GUSH)
        .assert_false();

    // 5. Scepter turns Gush into ground wave (7s CD, does NOT reflect off Lotus, bare aoe 260+24=284
    //    misses side_foe at dy=310; Gleipnir +60 -> 320+24=344 hits side_foe!).
    s.hero(foe).at(arena_east(450)).stop();
    s.hero(tide).scepter().refresh_hero(true, true);
    s.hero(foe).refresh_hero(true, true);
    s.hero(foe).use_item_on("item_lotus_orb", foe).until_cast();
    let m_sc = s.checkpoint();
    s.hero(tide)
        .cast_on(Ab::GUSH, arena_east(900))
        .until_effect(foe, Ef::TIDEHUNTER_GUSH);
    s.observe(tide)
        .ability(Ab::GUSH)
        .cooldown
        .assert_in(Interval::data("Scepter Gush 7s CD", 6.0.s()..=7.0.s()));
    s.advance(400.ms());
    s.observe(tide)
        .has_effect(Ef::TIDEHUNTER_GUSH)
        .assert_false();
    s.observe_damage_since(m_sc, side_foe)
        .by_ability(Ab::GUSH)
        .assert_eq(0);

    // Grant Gleipnir (+60 AoE -> 320+24=344 > 310) -> Scepter Gush wave now hits side_foe!
    s.hero(tide).item("item_gungir").refresh_hero(true, true);
    s.advance(100.ms());
    let m_gl = s.checkpoint();
    s.hero(tide)
        .cast_on(Ab::GUSH, arena_offset(900, 0))
        .until_effect(side_foe, Ef::TIDEHUNTER_GUSH);
    s.observe_damage_since(m_gl, side_foe)
        .by_ability(Ab::GUSH)
        .assert_in(Interval::data(
            "Gleipnir Scepter Gush hits side_foe at dy=310 (~269)",
            260..=275,
        ));
}

#[test]
fn tidehunter_gush_unit_target_bkb_midflight_deals_reduced_magic_damage() {
    // Live Dota 7029: when an enemy activates BKB while unit-target Gush is in flight, Gush
    // still deals reduced Magical damage (~82 = 280 * 0.728 * 0.4) and applies dormant
    // `modifier_tidehunter_gush` (un-slowed at 290 MS). DotaOSS (`systems/tidehunter.rs:138`)
    // early-returns on `is_spell_blocked`, dealing 0 damage and applying no modifier!
    let (mut s, [tide, foe]) = TestServer::arena([
        Seat::rad(HeroId::TIDEHUNTER)
            .level(10)
            .learn(Ab::GUSH, 4)
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION)
            .east(650)
            .level(1)
            .items(["item_black_king_bar", "item_heart", "item_heart"])
            .held()
            .no_auto_attack(),
    ])
    .build();

    // Positive control: normal Gush without BKB deals ~204 dmg + slows Lion to 174 MS.
    let m_ok = s.checkpoint();
    s.hero(tide)
        .cast_on(Ab::GUSH, foe)
        .until_effect(foe, Ef::TIDEHUNTER_GUSH);
    s.observe_damage_since(m_ok, foe)
        .by_ability(Ab::GUSH)
        .assert_in(Interval::data(
            "Normal R4 Gush (~204 vs L1 Lion)",
            198..=210,
        ));
    s.observe(foe).move_speed.assert_eq(fx(174));

    // Cast Gush again; Lion activates BKB mid-flight -> ~82 reduced Magic dmg + dormant Gush mod!
    s.hero(tide).refresh_hero(true, true);
    s.hero(foe).dispel(false, false);
    let m_bkb = s.checkpoint();
    s.hero(tide).cast_on(Ab::GUSH, foe).until_cast();
    s.advance(60.ms());
    s.hero(foe).use_item("item_black_king_bar").until_cast();
    s.advance(500.ms());
    s.observe_damage_since(m_bkb, foe)
        .by_ability(Ab::GUSH)
        .assert_in(Interval::data(
            "Unit-target Gush reduced Magic through BKB (~82)",
            74..=90,
        ));
    s.observe(foe).has_effect(Ef::TIDEHUNTER_GUSH).assert_true();
    s.observe(foe).move_speed.assert_eq(fx(290));
}

#[test]
#[ignore = "pv3 RED: the wave of Scepter Gush is a flat front instead of a circle of 260 units"]
fn scepter_gush_strikes_as_the_edge_of_its_wave_arrives() {
    let (mut s, [tidehunter, sven, axe]) = TestServer::arena([
        Seat::rad(HeroId::TIDEHUNTER)
            .level(18)
            .learn(Ab::GUSH, 4)
            .scepter(),
        Seat::dire(HeroId::SVEN).east(600),
        Seat::dire(HeroId::AXE).east(1400),
    ])
    .passive()
    .build();
    s.advance(100.ms());
    let wave = s.checkpoint();
    s.hero(tidehunter)
        .cast_on(Ab::GUSH, arena_east(500))
        .until_cast();
    // 1500 a second: the middle of the wave is 450 units out, its edge 710.
    s.advance(300.ms());
    // Control: it is nowhere near the other.
    s.observe_damage_since(wave, axe).total().assert_eq(0);
    s.observe_damage_since(wave, sven)
        .total()
        .assert_in(Interval::data(
            "280 through 27 % magic resistance",
            203..=206,
        ));
}
