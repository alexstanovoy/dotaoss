//! Comprehensive parity scenarios for Kobold Cup (`item_kobold_cup`, Tier 1 neutral artifact,
//! Dota 7.42a build 7029).
//!
//! KV (`items.txt` / `neutral_items.txt`): Tier 1 (`0:00`, craft cost `6` Madstone, `pool_d`),
//! `IMMEDIATE | NO_TARGET`, `40` mana, `40 s` CD, `movespeed_pct = 10`, `buff_radius = 1000`
//! (NOT widened by AoE bonus), `buff_duration = 8`.
mod legacy_non_vscript;

use dotaoss_proto::{AbilityId, ControlKind, HeroId, Target, Team};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{DurationExt, Interval, Seat, TestServer, arena_east, item};

use dotaoss_scenarios::helpers::fx;

#[test]
fn kobold_cup_10pct_ms_1000_radius_no_aoe_widen_allies_creeps_40_mana_40s_cd_and_8s_dur() {
    // L1 Lion (base MS 290) + Kobold Cup + Brawny L1 (0 MS bonus) + Shiva's Guard (+60 AoE)
    // + Yasha (+8% MS -> additive with +10% Kobold Cup = +18% -> 290 * 1.18 = 342.2).
    let (mut s, [lion, near_ally, far_ally, _foe]) = TestServer::arena([
        Seat::rad(HeroId::LION)
            .items(["item_shivas_guard", "item_yasha"])
            .neutral(1, "item_kobold_cup", Some(item("item_enhancement_brawny"))),
        Seat::rad(HeroId::TIDEHUNTER).east(950),
        Seat::rad(HeroId::SVEN).east(1040),
        Seat::dire(HeroId::LINA).east(2200),
    ])
    .passive()
    .build();

    let creep = s.spawn_demo_melee_creep(lion, Team::Radiant, arena_east(150));
    s.advance(100.ms());

    // Baseline before cast: Lion 290 * 1.06 = 307.4; Tide 300; Sven 325; Creep 325.
    s.observe(lion)
        .move_speed
        .assert_in(Interval::data("Lion +6% Yasha (307.4)", fx(306)..=fx(308)));
    s.observe(near_ally).move_speed.assert_eq(fx(300));
    s.observe(far_ally).move_speed.assert_eq(fx(325));
    s.observe(creep).move_speed.assert_eq(fx(325));

    // Cast Kobold Cup: costs 40 mana, 40 s CD!
    s.hero(lion).set_vitals(None, Some(200));
    s.hero(lion).use_neutral().until_cast();
    s.advance(100.ms());
    s.observe(lion)
        .mana
        .assert_in(Interval::data("200 - 40 mana = 160", 159..=163));
    s.observe(lion)
        .item("item_kobold_cup")
        .cooldown
        .assert_in(Interval::data("40 s Kobold Cup CD", 39.4.s()..=40.1.s()));

    // Additive +10% MS on self (290 * 1.16 = 336.4), near ally at 950 u (300 * 1.10 = 330),
    // and allied lane creep at 150 u (325 * 1.10 = 357.5).
    // Far ally at 1040 u is OUTSIDE 1000 u even with Shiva's +60 AoE (no AoE widen)!
    s.observe(lion)
        .move_speed
        .assert_in(Interval::data("Lion +16% (336.4)", fx(335)..=fx(338)));
    s.observe(near_ally)
        .move_speed
        .assert_in(Interval::data("Tide +10% (330)", fx(329)..=fx(331)));
    s.observe(creep)
        .move_speed
        .assert_in(Interval::data("Creep +10% (357.5)", fx(356)..=fx(359)));
    s.observe(far_ally).move_speed.assert_eq(fx(325));

    // Timeline check: still active at +7.0 s, expired by +8.5 s!
    s.advance(6.9.s());
    s.observe(near_ally).move_speed.assert_in(Interval::data(
        "Tide still +10% at 7.0 s",
        fx(329)..=fx(331),
    ));
    s.advance(1.5.s());
    s.observe(near_ally).move_speed.assert_eq(fx(300));
    s.observe(creep).move_speed.assert_eq(fx(325));
}

#[test]
fn kobold_cup_silence_break_mute_and_no_mana() {
    let (mut s, [lion, _foe]) = TestServer::arena([
        Seat::rad(HeroId::LION).neutral(
            1,
            "item_kobold_cup",
            Some(item("item_enhancement_brawny")),
        ),
        Seat::dire(HeroId::TIDEHUNTER).east(1500),
    ])
    .passive()
    .build();

    // Silence & Break allow casting Kobold Cup.
    s.hero(lion)
        .control(Target::None, ControlKind::Silence, 3.s())
        .break_passives(3.s());
    s.hero(lion).use_neutral().until_cast();
    s.observe(lion).move_speed.assert_eq(fx(319));

    // Insufficient mana (< 40) rejects Kobold Cup.
    s.advance(8.5.s());
    s.hero(lion)
        .refresh_hero(true, true)
        .set_vitals(None, Some(20));
    s.hero(lion)
        .try_use_item("item_kobold_cup")
        .expect_any_rejected();

    // Mute rejects Kobold Cup.
    s.hero(lion).refresh_hero(true, true).mute(3.s());
    s.hero(lion)
        .try_use_item("item_kobold_cup")
        .expect_any_rejected();
}

#[test]
fn kobold_cup_buff_dispelled_by_enemy_basic_dispel() {
    let (mut s, [lion, oracle]) = TestServer::arena([
        Seat::rad(HeroId::LION).neutral(
            1,
            "item_kobold_cup",
            Some(item("item_enhancement_brawny")),
        ),
        Seat::dire(HeroId::ORACLE)
            .east(400)
            .level(6)
            .learn(AbilityId::FORTUNES_END, 1),
    ])
    .passive()
    .build();

    s.hero(lion).use_neutral().until_cast();
    s.observe(lion).move_speed.assert_eq(fx(319));
    s.hero(oracle)
        .cast_on(AbilityId::FORTUNES_END, lion)
        .until_cast();
    s.advance(100.ms());
    s.hero(oracle).stop();
    s.advance(700.ms());
    // Control: Fortune's End landed (its root holds) in both engines.
    s.observe(lion).rooted.assert_true();
    s.observe(lion).move_speed.assert_eq(fx(290));
}

#[test]
fn kobold_cup_ordered_mid_tp_scroll_does_not_cancel_tp() {
    let (mut s, [lion, _foe]) = TestServer::arena([
        Seat::rad(HeroId::LION)
            .neutral(1, "item_kobold_cup", Some(item("item_enhancement_brawny")))
            .items(["item_tpscroll", "item_ancient_janggo"]),
        Seat::dire(HeroId::TIDEHUNTER).east(2200),
    ])
    .passive()
    .build();

    let fountain = s.fountain_pos(Team::Radiant);
    s.hero(lion).refresh_hero(true, true);
    s.hero(lion).use_item_on("item_tpscroll", fountain);
    s.advance(400.ms());
    // Control: an IGNORE_CHANNEL item ordered mid-channel goes off at once in both engines.
    s.hero(lion).use_item("item_ancient_janggo").until_cast();
    s.observe(lion)
        .item("item_ancient_janggo")
        .cooldown
        .assert_eq(45.s());
    s.hero(lion).use_neutral();
    s.advance(200.ms());
    // Live 7029 holds the order behind the channel: nothing has gone off yet...
    s.observe(lion)
        .item("item_kobold_cup")
        .cooldown
        .assert_eq(0.s());
    s.advance(3.3.s());
    // ...the TP lands at the fountain...
    s.observe(lion).pos.assert_within(
        fountain,
        Interval::data("TP Scroll completes to Radiant Fountain", fx(0)..=fx(900)),
    );
    // ...and the held order goes off right after the landing.
    s.observe(lion)
        .item("item_kobold_cup")
        .cooldown
        .assert_in(Interval::data(
            "held order fires as the TP lands, 0.6..=1.0 s before this read (live 39.2)",
            39.0.s()..=39.4.s(),
        ));
}

#[test]
fn kobold_cup_affects_bkb_ally_manta_illusions_and_octarine_cdr() {
    let (mut s, [lion, ally, _foe]) = TestServer::arena([
        Seat::rad(HeroId::LION)
            .neutral(1, "item_kobold_cup", None)
            .items(["item_octarine_core", "item_manta"]),
        Seat::rad(HeroId::LION)
            .east(300)
            .item("item_black_king_bar"),
        Seat::dire(HeroId::TIDEHUNTER).east(1500),
    ])
    .passive()
    .build();

    s.hero(lion).use_item("item_manta").until_cast();
    s.hero(ally).use_item("item_black_king_bar").until_cast();
    s.advance(300.ms());
    let illu = s.illusion(lion, 0);
    s.unit(illu).at(arena_east(120)).hold();

    s.hero(lion).use_neutral().until_cast();
    s.advance(100.ms());
    // Octarine Core (-20% CDR) reduces 40s Kobold Cup CD to 32s!
    s.observe(lion)
        .item("item_kobold_cup")
        .cooldown
        .assert_in(Interval::data(
            "Octarine Core 32s Kobold Cup CD",
            31.4.s()..=32.1.s(),
        ));
    // BKB'd ally receives +10% MS (290 -> 319); Manta illusion (+10% Manta + +10% Kobold Cup) = 352.64!
    s.observe(ally).move_speed.assert_eq(fx(319));
    s.observe(illu).move_speed.assert_in(Interval::data(
        "Manta illusion + Kobold Cup MS = 352.64",
        dotaoss_proto::Fixed::from_ratio(3525, 10)..=dotaoss_proto::Fixed::from_ratio(3528, 10),
    ));
}
