//! Oracle-verified parity tests for Enraged Wildkin (`npc_dota_neutral_enraged_wildkin`) and
//! Eimermole (`npc_dota_neutral_eimermole`) — stats, auras, Hurricane vector push, Break, BKB,
//! Linken's, Lotus Orb, and client-view tooltips.

use dotaoss_core::{Laying, NeutralAbility, NeutralKind, effect_stat};
use dotaoss_proto::{DemoUnit, HeroId, ItemId, Team};
use dotaoss_scenarios::Build as _;
use dotaoss_scenarios::helpers::prelude::*;
use dotaoss_testkit::{DurationExt, Interval, Seat, TestServer, arena_east, dist_units, offset};

const WILDKIN_TOUGHNESS_AURA: Ef = Ef(39);
const EIMERMOLE_MINERS: Ef = Ef(128);

const fn fx(n: i32) -> Fixed {
    Fixed::from_int(n)
}

#[test]
fn enraged_wildkin_base_stats_and_toughness_aura_radius_and_linger() {
    // Live Dota 7029 verified stats for `npc_dota_neutral_enraged_wildkin`:
    //   950 max HP, 400 max mana, 4 base + 3 Toughness Aura = 7 armor, 320 MS.
    //   Toughness Aura (`modifier_enraged_wildkin_toughness_aura_bonus`): +3 armor on allies
    //   within 1200u, lingers 0.50s on leaving, gone after 0.7s outside 1224u.
    let (mut s, [rad, ally, _dire]) = TestServer::arena([
        Seat::rad(Hero::LION)
            .at(offset(ARENA_WEST, -300, 0))
            .held()
            .no_auto_attack(),
        Seat::rad(Hero::SVEN).east(200).held().no_auto_attack(),
        Seat::dire(Hero::SVEN).east(1800).held().no_auto_attack(),
    ])
    .build();
    let wk = s.spawn_unit(
        rad,
        Team::Radiant,
        DemoUnit::Neutral {
            id: NeutralKind::EnragedWildkin.id(),
        },
        ARENA_WEST,
    );
    s.advance(100.ms());
    s.unit(wk).hold();
    s.advance(250.ms());

    s.observe(wk).max_hp.assert_eq(950);
    s.observe(wk).max_mana.assert_eq(400);
    s.observe(wk).armor.assert_eq(fx(7));
    s.observe(wk).move_speed.assert_eq(fx(320));

    // Allied Sven (L1 base armor 3.0) within 1200u gains +3 armor -> 6.0.
    s.observe(ally)
        .has_effect(WILDKIN_TOUGHNESS_AURA)
        .assert_true();
    s.observe(ally).armor.assert_eq(fx(6));

    // Move ally outside 1224u (to 1350u): aura lingers at 200ms, drops by 750ms.
    s.hero(ally).at(arena_east(1350)).hold();
    s.advance(200.ms());
    s.observe(ally)
        .has_effect(WILDKIN_TOUGHNESS_AURA)
        .assert_true();
    s.observe(ally).armor.assert_eq(fx(6));
    s.advance(550.ms());
    s.observe(ally)
        .has_effect(WILDKIN_TOUGHNESS_AURA)
        .assert_false();
    s.observe(ally).armor.assert_eq(fx(3));
}

/// Enraged Wildkin Hurricane is a unit-targeted spell blocked by Linken's Sphere (pops Linken's
/// 14s CD and leaves the target unmoved); live Dota 7029 omits `TriggerSpellAbsorb` on Hurricane.
#[test]
fn enraged_wildkin_hurricane_is_blocked_by_linkens_sphere() {
    let (mut s, [rad, ally, foe_link]) = TestServer::arena([
        Seat::rad(Hero::LION)
            .at(offset(ARENA_WEST, -300, 0))
            .held()
            .no_auto_attack(),
        Seat::rad(Hero::SVEN)
            .east(150)
            .item("item_black_king_bar")
            .held()
            .no_auto_attack(),
        Seat::dire(Hero::LION)
            .at(offset(ARENA_WEST, 150, 150))
            .item("item_sphere")
            .held()
            .no_auto_attack(),
    ])
    .build();
    let wk = s.spawn_unit(
        rad,
        Team::Radiant,
        DemoUnit::Neutral {
            id: NeutralKind::EnragedWildkin.id(),
        },
        ARENA_WEST,
    );
    s.advance(100.ms());
    s.unit(wk).hold();
    s.advance(150.ms());

    // 1. Hurricane on Linken's enemy: Linken's pops and target stays put.
    let link_start = offset(ARENA_WEST, 150, 150);
    s.unit(wk)
        .cast_on(NeutralAbility::Hurricane.id(), foe_link)
        .until_cast();
    s.advance(1.2.s());
    s.observe(foe_link)
        .item("item_sphere")
        .cooldown
        .expect_dota_bug(
            "dota-742a-7029-wildkin-hurricane-skips-linkens",
            "Wildkin Hurricane is blocked by Linken's Sphere (live 7029 omits TriggerSpellAbsorb)",
        )
        .assert_in(Interval::data(
            "Linken's 14s CD popped",
            12.0.s()..=13.5.s(),
        ));
    s.observe(foe_link)
        .pos
        .expect_dota_bug(
            "dota-742a-7029-wildkin-hurricane-skips-linkens",
            "Wildkin Hurricane is blocked by Linken's Sphere (live 7029 omits TriggerSpellAbsorb)",
        )
        .assert_within(
            link_start,
            Interval::data("blocked target unmoved", fx(0)..=fx(5)),
        );

    // 2. Control: wait out 30s Hurricane CD, then Hurricane on BKB'd ally pushes ally cleanly.
    s.advance(30.s());
    s.hero(ally).use_item("item_black_king_bar").until_cast();
    s.advance(100.ms());
    s.observe(ally).debuff_immune.assert_true();
    let ally_start = arena_east(150);
    s.unit(wk)
        .cast_on(NeutralAbility::Hurricane.id(), ally)
        .until_cast();
    s.advance(1.2.s());
    s.observe(ally).pos.assert_outside(ally_start, fx(180));
}

/// Enraged Wildkin Hurricane is a unit-targeted spell reflected by Lotus Orb onto the Wildkin;
/// live Dota 7029 omits `TriggerSpellReflect` on Hurricane.
#[test]
fn enraged_wildkin_hurricane_is_reflected_by_lotus_orb() {
    let (mut s, [rad, foe]) = TestServer::arena([
        Seat::rad(Hero::LION)
            .at(offset(ARENA_WEST, -300, 0))
            .held()
            .no_auto_attack(),
        Seat::dire(Hero::AXE)
            .east(250)
            .item("item_lotus_orb")
            .held()
            .no_auto_attack(),
    ])
    .build();
    let wk = s.spawn_unit(
        rad,
        Team::Radiant,
        DemoUnit::Neutral {
            id: NeutralKind::EnragedWildkin.id(),
        },
        ARENA_WEST,
    );
    s.advance(100.ms());
    s.unit(wk).hold();
    s.advance(150.ms());

    s.hero(foe).use_item_on("item_lotus_orb", foe).until_cast();
    s.advance(100.ms());
    s.unit(wk)
        .cast_on(NeutralAbility::Hurricane.id(), foe)
        .until_cast();
    s.advance(1.3.s());
    // Control: enemy Axe was pushed.
    s.observe(foe).pos.assert_outside(arena_east(250), fx(180));
    // Lotus Orb reflects Hurricane back onto the Wildkin (live 7029 omits spell reflect check).
    s.observe(wk)
        .pos
        .expect_dota_bug(
            "dota-742a-7029-wildkin-hurricane-skips-lotus",
            "Wildkin Hurricane is reflected by Lotus Orb (live 7029 omits TriggerSpellReflect)",
        )
        .assert_outside(ARENA_WEST, fx(180));
}

#[test]
fn enraged_wildkin_hurricane_pushes_400u_in_half_a_second() {
    // Live Dota 7029 and dotaoss both push 400u within 0.50s (800 u/s) of Hurricane cast.
    let (mut s, [rad, foe]) = TestServer::arena([
        Seat::rad(Hero::LION)
            .at(offset(ARENA_WEST, -300, 0))
            .held()
            .no_auto_attack(),
        Seat::dire(Hero::PUDGE).east(250).held().no_auto_attack(),
    ])
    .build();
    let wk = s.spawn_unit(
        rad,
        Team::Radiant,
        DemoUnit::Neutral {
            id: NeutralKind::EnragedWildkin.id(),
        },
        ARENA_WEST,
    );
    s.advance(100.ms());
    s.unit(wk).hold();
    s.advance(150.ms());

    let start = arena_east(250);
    s.unit(wk)
        .cast_on(NeutralAbility::Hurricane.id(), foe)
        .until_cast();
    s.advance(550.ms());
    s.observe(foe).pos.assert_outside(start, fx(350));
}

#[test]
fn eimermole_base_stats_miners_aura_heal_regen_bkb_and_break() {
    // Live Dota 7029 verified stats & Miner's Aura for `npc_dota_neutral_eimermole`:
    //   700 max HP, 0 max mana, 3 armor, 320 MS.
    //   Miner's Aura (`modifier_eimermole_miners`): -20% health restoration on enemies (reduces
    //   both HP regen and Mekansm direct heal 250 -> 200); suppressed by BKB (HeldOff -> full
    //   regen restored while BKB'd); disabled by Silver Edge Break (full regen restored).
    let (mut s, [rad, se_hero, _dire]) = TestServer::arena([
        Seat::rad(Hero::PUDGE)
            .east(300)
            .item("item_ring_of_tarrasque")
            .item("item_mekansm")
            .item("item_black_king_bar")
            .held()
            .no_auto_attack(),
        Seat::rad(Hero::SVEN)
            .at(offset(ARENA_WEST, -120, 0))
            .item("item_silver_edge")
            .held()
            .no_auto_attack(),
        Seat::dire(Hero::SVEN).east(1800).held().no_auto_attack(),
    ])
    .build();
    let mole = s.spawn_demo_neutral_at(rad, NeutralKind::Eimermole, ARENA_WEST);
    s.advance(100.ms());
    s.unit(mole).hold();
    s.advance(250.ms());

    // Base stats check.
    s.observe(mole).max_hp.assert_eq(700);
    s.observe(mole).max_mana.assert_eq(0);
    s.observe(mole).armor.assert_eq(fx(3));
    s.observe(mole).move_speed.assert_eq(fx(320));
    s.observe(rad).has_effect(EIMERMOLE_MINERS).assert_true();

    // 1. Direct heal (Mekansm 250) cut by 20% -> 200 (+ ~1..3 HP regen).
    s.set_hp(rad, 200);
    s.hero(rad).use_item("item_mekansm").until_cast();
    s.advance(150.ms());
    s.observe(rad).hp.assert_in(Interval::data(
        "Mekansm 250 * 0.80 under Eimermole Miner's Aura from 200 -> 400..=406",
        398..=408,
    ));

    // 2. HP regen over 5s inside Miner's Aura (Pudge L1 + Ring of Tarrasque + Mek aura = 20.50
    //    bare -> 16.40/s under -20% -> +82 HP over 5s from 200 -> 282).
    s.set_hp(rad, 200);
    s.advance(5.s());
    s.observe(rad).hp.assert_in(Interval::data(
        "5s regen under Eimermole (-20%): 16.40/s * 5s from 200 = 282",
        278..=287,
    ));

    // 3. BKB suppresses Miner's Aura restoration cut: 20.50/s * 5s from 200 = 302.5.
    s.hero(rad).use_item("item_black_king_bar").until_cast();
    s.set_hp(rad, 200);
    s.advance(5.s());
    s.observe(rad).hp.assert_in(Interval::data(
        "5s regen under BKB (full 20.50/s): +102.5 from 200 = 302..303",
        299..=307,
    ));

    // Wait out remaining BKB, then Silver Edge Break on Eimermole restores full 20.50/s regen.
    s.advance(4.5.s());
    s.observe(rad).debuff_immune.assert_false();
    s.hero(se_hero).use_item("item_silver_edge").until_cast();
    s.advance(100.ms());
    s.hero(se_hero).attack(mole).until_hit_on(mole);
    s.hero(se_hero).stop();
    s.advance(200.ms());
    s.set_hp(rad, 200);
    s.advance(3.s());
    s.observe(rad).hp.assert_in(Interval::data(
        "3s regen while Eimermole is Broken (full 20.50/s): +61.5 from 200 = 261..262",
        258..=266,
    ));
}

#[test]
fn eimermole_miners_aura_reaches_its_kv_1000_radius() {
    // `eimermole_miners_aura` KV sets `"radius" "1000"` (and tooltip displays `RADIUS: 1000`).
    // Controls: 500u is inside the aura and 1100u is outside in both engines.
    // Live Dota 7029 bug: both wild and player-owned Eimermoles cap `modifier_eimermole_miners`
    // at 600u + 24u hero hull (624u=true, 625u=false), contradicting its own 1000u KV & tooltip.
    let (mut s, [rad, near_500, mid_750, far_1100]) = TestServer::arena([
        Seat::rad(Hero::LION)
            .at(offset(ARENA_WEST, -300, 0))
            .held()
            .no_auto_attack(),
        Seat::rad(Hero::SVEN).east(500).held().no_auto_attack(),
        Seat::rad(Hero::SVEN).east(750).held().no_auto_attack(),
        Seat::rad(Hero::SVEN).east(1100).held().no_auto_attack(),
    ])
    .build();
    let mole = s.spawn_demo_neutral_at(rad, NeutralKind::Eimermole, ARENA_WEST);
    s.advance(100.ms());
    s.unit(mole).hold();
    s.advance(250.ms());

    // Controls (equal in both engines): 500u inside, 1100u outside.
    s.observe(near_500)
        .has_effect(EIMERMOLE_MINERS)
        .assert_true();
    s.observe(far_1100)
        .has_effect(EIMERMOLE_MINERS)
        .assert_false();
    // KV rule: 750u is within the 1000u script & tooltip radius.
    s.observe(mid_750)
        .has_effect(EIMERMOLE_MINERS)
        .expect_dota_bug(
            "dota-742a-7029-eimermole-miners-aura-600-radius",
            "Live Dota 7029 cuts off modifier_eimermole_miners at 600u + 24u hero hull (624u=true, 625u=false), contradicting its own 1000u KV radius and tooltip",
        )
        .assert_true();
}

mod dotaoss_only {
    use super::*;

    #[test]
    fn enraged_wildkin_toughness_aura_has_a_stat_row_for_its_armor() {
        let laying = Laying::unbonused(0).with_neutral(NeutralAbility::ToughnessAura, 1);
        let row = effect_stat(WILDKIN_TOUGHNESS_AURA, &laying);
        assert_eq!(row.map(|s| s.armor), Some(Fixed::from_int(3)));
    }

    #[test]
    fn eimermole_miners_aura_has_a_stat_row_for_its_restoration_cut() {
        let laying = Laying::unbonused(0).with_neutral(NeutralAbility::MinersAura, 1);
        let row = effect_stat(EIMERMOLE_MINERS, &laying);
        assert_eq!(
            row.map(|s| s.restoration_cut_bp),
            Some(2000),
            "expected Eimermole Miner's Aura -20% (2000 bp) restoration cut stat row"
        );
    }

    #[test]
    fn enraged_wildkin_hurricane_applies_its_modifier_to_the_target() {
        let (mut s, [rad, foe]) = TestServer::arena([
            Seat::rad(Hero::LION).held().no_auto_attack(),
            Seat::dire(Hero::PUDGE).east(200).held().no_auto_attack(),
        ])
        .build();
        let wk = s.spawn_unit(
            rad,
            Team::Radiant,
            DemoUnit::Neutral {
                id: NeutralKind::EnragedWildkin.id(),
            },
            ARENA_WEST,
        );
        s.advance(100.ms());
        s.unit(wk).hold();
        s.advance(100.ms());
        s.unit(wk)
            .cast_on(NeutralAbility::Hurricane.id(), foe)
            .until_cast();
        s.advance(100.ms());
        let keys: Vec<&'static str> = s
            .view(foe)
            .effects
            .iter()
            .filter_map(|e| e.id.key())
            .collect();
        assert!(
            keys.contains(&"modifier_enraged_wildkin_hurricane"),
            "expected modifier_enraged_wildkin_hurricane on target during push, got {keys:?}"
        );
    }
}

#[test]
#[ignore = "pv3 RED: the push breaks a town portal"]
fn hurricane_pushes_a_hero_without_breaking_his_town_portal() {
    let (mut s, [lion, foe]) = TestServer::arena([
        Seat::rad(HeroId::LION).level(7),
        Seat::dire(HeroId::SVEN)
            .east(400)
            .item(ItemId::HEART)
            .item("item_tpscroll"),
    ])
    .passive()
    .build();
    let ripper = s.dominate_neutral(lion, NeutralKind::EnragedWildkin, arena_east(80));
    s.hero(foe).refresh_hero(true, true);
    let home = s.fountain_stand_pos(Team::Dire);
    s.hero(foe).use_item_on("item_tpscroll", home);
    s.advance(700.ms());
    assert!(s.view(foe).is_channeling());
    let stood = s.view(foe).pos;
    s.unit(ripper)
        .cast_on(NeutralAbility::Hurricane.id(), foe)
        .until_cast();
    s.advance(700.ms());
    // Control: he was pushed.
    assert!(dist_units(stood, s.view(foe).pos) > 300);
    assert!(s.view(foe).is_channeling(), "he still reads the scroll");
}

#[test]
#[ignore = "pv3 RED: the slam asks for the centre of whom it strikes"]
fn miners_slam_strikes_a_hero_whose_edge_it_reaches() {
    let (mut s, [lion, near, far]) = TestServer::arena([
        Seat::rad(HeroId::LION).level(20).offset(-500, 500),
        Seat::dire(HeroId::SVEN).east(300).items([ItemId::HEART; 2]),
        Seat::dire(HeroId::SVEN).east(612).items([ItemId::HEART; 2]),
    ])
    .passive()
    .build();
    let foreman = s.dominate_neutral(lion, NeutralKind::EimermoleForeman, arena_east(0));
    s.unit(foreman).at(arena_east(0)).hold();
    s.hero(near).at(arena_east(300)).hold();
    s.hero(far).at(arena_east(612)).hold();
    s.advance(200.ms());
    let ordered = s.checkpoint();
    s.unit(foreman)
        .cast_on(NeutralAbility::MinersSlam.id(), arena_east(300))
        .until_cast();
    s.advance(1.5.s());
    s.observe_damage_since(ordered, near).assert_gt(0);
    // It strikes 300 around a spot 300 ahead: his centre is 12 past that, his edge is not.
    s.observe_damage_since(ordered, far).assert_gt(0);
}

#[test]
#[ignore = "pv3 RED: the push moves a debuff immune hero"]
fn hurricane_does_not_move_a_hero_under_black_king_bar() {
    let (mut s, [lion, foe]) = TestServer::arena([
        Seat::rad(HeroId::LION).level(20).offset(-500, 500),
        Seat::dire(HeroId::SVEN)
            .level(20)
            .east(450)
            .item(ItemId::HEART)
            .item("item_black_king_bar"),
    ])
    .passive()
    .build();
    let ripper = s.dominate_neutral(lion, NeutralKind::EnragedWildkin, arena_east(120));
    s.hero(foe).use_item("item_black_king_bar").until_cast();
    s.advance(100.ms());
    let stood = s.view(foe).pos;
    s.unit(ripper)
        .cast_on(NeutralAbility::Hurricane.id(), foe)
        .until_cast();
    s.advance(1.0.s());
    assert!(dist_units(stood, s.view(foe).pos) < 50);
}
