//! Comprehensive Dota 7.42a (`build 7029`) parity tests for Satyr Mindstealer / Soulstealer
//! (`npc_dota_neutral_satyr_soulstealer`), its Mana Burn (`satyr_soulstealer_mana_burn`), and
//! its Mana Aura (`forest_troll_high_priest_mana_aura`).

use dotaoss_core::{Laying, NeutralAbility, NeutralKind, effect_stat};
use dotaoss_proto::{ControlKind, Fixed, HeroId, ItemId, Vec2};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{
    ARENA_WEST, DurationExt, Interval, Seat, SeatHandle, TestServer, UnitHandle, arena_east,
    arena_offset,
};

use dotaoss_scenarios::helpers::spell_fx;

/// Spawns a Satyr Soulstealer 150u east of `rad`, lets it initialize for 100ms (needed by live
/// Dota before `CAST_TARGET` on freshly created units), dominates it, and parks it at `at`.
fn dominate_satyr(s: &mut TestServer, rad: SeatHandle, at: Vec2) -> UnitHandle {
    let satyr = s.spawn_demo_neutral_at(rad, NeutralKind::SatyrSoulstealer, arena_east(150));
    s.unit(satyr).stop();
    s.advance(100.ms());
    s.hero(rad)
        .use_item_on(ItemId::HELM_OF_THE_DOMINATOR, satyr)
        .until_cast();
    s.advance(100.ms());
    s.unit(satyr).at(at).hold();
    satyr
}

#[test]
fn satyr_soulstealer_base_stats_mana_aura_radius_linger_non_stacking_and_break() {
    // Live Dota 7029 `npc_dota_neutral_satyr_soulstealer`:
    //   HP 600, MP 300, Armor 2, MR 0%, dmg 21..23, MS 270.
    // `forest_troll_high_priest_mana_aura`:
    //   +1.75 mana/s to allies & self within 1200u (dominated), non-stacking, 0.5s linger,
    //   disabled by Break (`IsBreakable = 1`).
    let aura_fx = spell_fx(NeutralAbility::ManaAura);
    let (mut s, [rad, ally, far_ally, foe]) = TestServer::arena([
        Seat::rad(HeroId::SHADOW_FIEND)
            .offset(0, -250)
            .level(10)
            .item(ItemId::HELM_OF_THE_DOMINATOR),
        Seat::rad(HeroId::AXE).east(400),
        Seat::rad(HeroId::AXE).east(1450), // outside 1200u from ARENA_WEST and east(150)
        Seat::dire(HeroId::LION).east(1600),
    ])
    .passive()
    .build();

    // 1. Bare spawned Satyr Soulstealer base stats (before Dominator bonuses!).
    let bare = s.spawn_demo_neutral_at(rad, NeutralKind::SatyrSoulstealer, arena_offset(0, 600));
    s.unit(bare).stop();
    s.advance(100.ms());
    s.observe(bare).max_hp.assert_eq(600);
    s.observe(bare).max_mana.assert_eq(300);
    s.observe(bare).armor.assert_eq(Fixed::from_int(2));
    s.observe(bare).move_speed.assert_eq(Fixed::from_int(270));
    s.hero(rad).destroy(bare);
    s.advance(200.ms());

    // 2. Dominate Satyr Soulstealer at ARENA_WEST:
    //    L1 Axe base mana regen = 18 * 0.05 = 0.90/s; with +1.75 Mana Aura = 2.65/s!
    //    Over 10.0s from 100 mana: ally gains +26.5 -> 126..127, far_ally gains +9.0 -> 109!
    let satyr = dominate_satyr(&mut s, rad, ARENA_WEST);
    s.advance(300.ms());
    s.observe(ally).has_effect(aura_fx).assert_true();
    s.observe(far_ally).has_effect(aura_fx).assert_false();

    s.set_mana(ally, 100);
    s.set_mana(far_ally, 100);
    s.advance(10.s());
    s.observe(ally).mana.assert_in(Interval::data(
        "L1 Axe + Satyr Mana Aura (2.65/s * 10s from 100 = 126.5)",
        125..=128,
    ));
    s.observe(far_ally).mana.assert_in(Interval::data(
        "L1 Axe outside 1200u bare regen (0.90/s * 10s from 100 = 109.0)",
        108..=110,
    ));

    // 3. Linger 0.5s: move ally outside 1200u -> still has buff at +0.2s, gone by +0.8s!
    s.hero(ally).at(arena_east(1350)).stop();
    s.advance(200.ms());
    s.observe(ally).has_effect(aura_fx).assert_true();
    s.advance(600.ms());
    s.observe(ally).has_effect(aura_fx).assert_false();

    // 4. Break disables Satyr Mana Aura (`IsBreakable = 1`): over 4.0s under Break, ally gains
    //    only bare 0.90 * 4 = +3.6 mana (103..104), NOT 2.65 * 4 = +10.6 (110..111)!
    s.hero(ally).at(arena_east(400)).stop();
    s.advance(300.ms());
    s.hero(foe).control(satyr, ControlKind::Break, 4.5.s());
    s.advance(200.ms());
    s.set_mana(ally, 100);
    s.advance(4.s());
    s.observe(ally).mana.assert_in(Interval::data(
        "Broken Satyr Mana Aura: ally gets bare 0.90/s * 4s = 103.6",
        103..=105,
    ));
}

#[test]
fn satyr_soulstealer_mana_burn_damage_partial_mana_linkens_and_lotus() {
    // Live Dota 7029 `satyr_soulstealer_mana_burn` (L1):
    //   50 mana cost, 18s CD, 600 range, 0.3s cast point.
    //   Burns `20 + 1.0 * target_INT` mana and deals equal Magical damage:
    //   - On L1 Lion (19 INT, 303 max mana, 27.375% MR): burns 39 mana (303 -> 264) and deals
    //     39 * 0.72625 = 28.32 -> 28..29 Magical damage!
    //   - Partial mana (15 mana remaining): burns only 15 mana and deals 15 * 0.72625 = 10.89 -> 10..11 damage!
    //   - Linken's Sphere blocks Mana Burn (0 mana lost, Sphere on 14s CD).
    //   - Lotus Orb reflects Mana Burn back onto the 0-INT Satyr (burns 20 mana, deals 20 Magical dmg on 0% MR Satyr)!
    let (mut s, [rad, foe, link_foe, lotus_foe]) = TestServer::arena([
        Seat::rad(HeroId::SHADOW_FIEND)
            .offset(0, -250)
            .level(10)
            .item(ItemId::HELM_OF_THE_DOMINATOR),
        Seat::dire(HeroId::LION).east(350).item(ItemId::HEART),
        Seat::dire(HeroId::LION)
            .offset(350, 200)
            .item("item_sphere"),
        Seat::dire(HeroId::LION)
            .offset(350, -200)
            .item(ItemId::LOTUS_ORB)
            .item(ItemId::HEART),
    ])
    .passive()
    .build();

    let satyr = dominate_satyr(&mut s, rad, ARENA_WEST);
    s.advance(100.ms());

    // 1. Full L1 Mana Burn on 19-INT L1 Lion: burns 39 mana, deals 28..29 Magical damage, 18s CD!
    let m1 = s.checkpoint();
    s.unit(satyr)
        .cast_on(NeutralAbility::ManaBurn.id(), foe)
        .until_cast();
    s.advance(100.ms());
    s.observe(satyr)
        .ability(NeutralAbility::ManaBurn.id())
        .cooldown
        .assert_in(Interval::data("Mana Burn 18s CD", 17.5.s()..=18.0.s()));
    s.observe(foe).mana.assert_in(Interval::data(
        "L1 Lion 303 - 39 = 264 mana (+ <=1 regen)",
        263..=266,
    ));
    s.observe_damage_since(m1, foe)
        .by_ability(NeutralAbility::ManaBurn.id())
        .assert_in(Interval::data("39 * 0.72625 = 28.3", 28..=30));

    // 2. Partial mana (15 mana) after waiting out 18s CD: burns 15 -> 0 mana, deals ~11 damage!
    s.advance(18.5.s());
    s.set_mana(foe, 15);
    let m2 = s.checkpoint();
    s.unit(satyr)
        .cast_on(NeutralAbility::ManaBurn.id(), foe)
        .until_cast();
    s.advance(100.ms());
    s.observe(foe)
        .mana
        .assert_in(Interval::data("burned to 0 (+ <=1 regen)", 0..=1));
    s.observe_damage_since(m2, foe)
        .by_ability(NeutralAbility::ManaBurn.id())
        .assert_in(Interval::data("15 * 0.72625 = 10.9", 10..=12));

    // 3. Linken's Sphere blocks Mana Burn!
    s.advance(18.5.s());
    let m3 = s.checkpoint();
    s.unit(satyr)
        .cast_on(NeutralAbility::ManaBurn.id(), link_foe)
        .until_cast();
    s.advance(100.ms());
    s.observe_damage_since(m3, link_foe)
        .by_ability(NeutralAbility::ManaBurn.id())
        .assert_eq(0);
    s.observe(link_foe)
        .item("item_sphere")
        .cooldown
        .assert_in(Interval::data(
            "Linken's triggered (14s CD)",
            13.4.s()..=14.0.s(),
        ));

    // 4. Lotus Orb reflects Mana Burn onto the 0-INT Satyr (20 + 0 = 20 mana burned & 20 dmg)!
    s.advance(18.5.s());
    s.hero(lotus_foe)
        .use_item_on(ItemId::LOTUS_ORB, lotus_foe)
        .until_cast();
    let m4 = s.checkpoint();
    s.unit(satyr)
        .cast_on(NeutralAbility::ManaBurn.id(), lotus_foe)
        .until_cast();
    s.advance(150.ms());
    s.observe_damage_since(m4, satyr)
        .by_ability(NeutralAbility::ManaBurn.id())
        .assert_in(Interval::data(
            "Reflected Mana Burn on 0-INT 0%-MR Satyr deals 20 Magical damage",
            19..=21,
        ));
}

#[test]
#[ignore = "pv3 RED: Satyr Soulstealer Mana Burn burns mana and deals damage through Debuff Immunity (BKB) because neutral_mana_burn skips spell_immune check (live act damage_taken=0, mana=250; dotaoss 12, 211)"]
fn satyr_soulstealer_mana_burn_does_not_burn_bkb_target() {
    // Live Dota 7029: Satyr Soulstealer Mana Burn does NOT pierce Debuff Immunity (BKB):
    // casting on a BKB target is blocked (0 mana burned, 0 damage), while casting on a non-BKB
    // control target burns 39 mana and deals ~28 Magical damage.
    let (mut s, [rad, ctrl_foe, bkb_foe]) = TestServer::arena([
        Seat::rad(HeroId::SHADOW_FIEND)
            .offset(0, -250)
            .level(10)
            .item(ItemId::HELM_OF_THE_DOMINATOR),
        Seat::dire(HeroId::LION).east(350).item(ItemId::HEART),
        Seat::dire(HeroId::LION)
            .offset(350, 200)
            .item("item_black_king_bar")
            .item(ItemId::HEART),
    ])
    .passive()
    .build();

    let satyr = dominate_satyr(&mut s, rad, ARENA_WEST);
    s.advance(100.ms());

    // Control: non-BKB Lion loses 39 mana (303 -> ~264) and takes ~28 damage.
    let m_ctrl = s.checkpoint();
    s.unit(satyr)
        .cast_on(NeutralAbility::ManaBurn.id(), ctrl_foe)
        .until_cast();
    s.advance(100.ms());
    s.observe_damage_since(m_ctrl, ctrl_foe)
        .by_ability(NeutralAbility::ManaBurn.id())
        .assert_in(Interval::data(
            "Control non-BKB Lion takes 28..29 dmg",
            28..=30,
        ));

    // BKB Lion after waiting out 18s CD: Mana Burn must deal 0 damage and burn 0 mana!
    s.advance(18.5.s());
    s.hero(bkb_foe).use_item("item_black_king_bar").until_cast();
    s.set_mana(bkb_foe, 250);
    let m_bkb = s.checkpoint();
    s.unit(satyr)
        .try_cast_on(NeutralAbility::ManaBurn.id(), bkb_foe)
        .allow_rejected();
    s.advance(500.ms());
    s.observe_damage_since(m_bkb, bkb_foe)
        .by_ability(NeutralAbility::ManaBurn.id())
        .assert_eq(0);
    s.observe(bkb_foe).mana.assert_in(Interval::data(
        "BKB Lion loses 0 mana from Satyr Mana Burn (250 + ~0.5 regen)",
        250..=252,
    ));
}

#[test]
#[ignore = "pv3 RED: effect_stat has no row for Satyr Soulstealer Mana Aura mana regeneration (live Dota 7029 tooltip prints +1.75/s; dotaoss None)"]
fn satyr_soulstealer_mana_aura_has_a_stat_row_for_its_mana_regen() {
    // Live Dota 7029 `DOTA_Tooltip_modifier_forest_troll_high_priest_mana_aura_bonus_Description`
    // prints `%fMODIFIER_PROPERTY_MANA_REGEN_CONSTANT%` (+1.75 mana regen/s).
    let laying = Laying::unbonused(0).with_neutral(NeutralAbility::ManaAura, 1);
    let row = effect_stat(spell_fx(NeutralAbility::ManaAura), &laying);
    assert_eq!(row.map(|s| s.delta.mana_regen_hundredths), Some(175));
}
