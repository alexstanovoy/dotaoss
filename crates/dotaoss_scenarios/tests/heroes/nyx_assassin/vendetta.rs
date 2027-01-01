//! Section E: R — Vendetta (`nyx_assassin_vendetta`).

use dotaoss_scenarios::Build as _;
use std::time::Duration;

use dotaoss_proto::{AbilityId as Ab, EffectId as Ef, HeroId, ItemId, TalentSlot, Team};
use dotaoss_testkit::{
    ARENA_WEST, DurationExt, Interval, Seat, TestServer, arena_east, arena_offset,
};

use super::{fx, nyx_passive_vs};

#[test]
fn vendetta_rank_sweep_mana_cd_ms_pure_damage_break_and_bkb_pierce() {
    // Ranks 1..3 (Dota 7.42a build 7029):
    // Mana = 180 / 240 / 300, CD = 80 / 70 / 60s, movement_speed = +16 / 18 / 20%,
    // bonus_damage = 300 / 400 / 500 Pure (pierces BKB!), break_duration = 4.0s!
    // L18 Nyx base MS = 310 + 23 (Scarab L18: 5+18) = 333 -> +16/18/20% -> 386 / 393 / 400!
    for (rank, mana_cost, cd_s, ms_pct, pure_dmg) in [
        (1u8, 180, 80u64, 16, 300),
        (2, 240, 70, 18, 400),
        (3, 300, 60, 20, 500),
    ] {
        let (mut s, [nyx, pudge]) = nyx_passive_vs(18, &[(Ab::VENDETTA, rank)], HeroId::PUDGE, 150);
        s.hero(nyx).set_vitals(None, Some(400));
        s.hero(pudge)
            .item("item_black_king_bar")
            .item(ItemId::HEART);
        s.advance(100.ms());

        s.hero(nyx).cast(Ab::VENDETTA).until_cast();
        s.observe(nyx).mana.assert_in(Interval::data(
            "Vendetta rank mana cost",
            (400 - mana_cost - 2)..=(400 - mana_cost + 3),
        ));
        s.observe(nyx)
            .ability(Ab::VENDETTA)
            .cooldown
            .assert_in(Interval::data(
                "Vendetta rank CD right after cast",
                Duration::from_secs(cd_s - 1)..=Duration::from_secs(cd_s),
            ));
        s.observe(nyx).invisible.assert_true();
        let exp_ms = 333 * (100 + ms_pct) / 100;
        s.observe(nyx).move_speed.assert_in(Interval::data(
            "Vendetta rank MS bonus",
            fx(exp_ms - 5)..=fx(exp_ms + 5),
        ));

        // Activate BKB on Pudge -> Vendetta attack STILL deals exact Pure damage & 4s Break!
        s.hero(pudge).use_item("item_black_king_bar").until_cast();
        s.advance(100.ms());
        let m = s.checkpoint();
        s.hero(nyx).attack(pudge);
        s.advance(0.6.s());
        s.hero(nyx).hold();
        s.observe_damage_since(m, pudge)
            .by_ability(Ab::VENDETTA)
            .assert_eq(pure_dmg);
        s.observe(nyx).invisible.assert_false();
        s.observe(pudge).broken.assert_true();
        s.advance(3.1.s()); // ~3.5s < 4.0s -> still broken
        s.observe(pudge).broken.assert_true();
        s.advance(0.8.s()); // ~4.3s > 4.0s -> Break ended!
        s.observe(pudge).broken.assert_false();
    }
}

#[test]
fn vendetta_l15r_damage_shard_cd_550_ms_under_slow_and_cast_breaks_without_proc() {
    // 1. L15R TalentSlot::of::<3>() (+50 bonus dmg -> 550 Pure) + Shard (-10s CD -> 50s at R3, +200 MS -> 550 MS,
    //    holds 550 MS under Crystal Nova slow!)
    let (mut s, [nyx, cm]) = TestServer::arena([
        Seat::rad(HeroId::NYX_ASSASSIN)
            .level(18)
            .skills(&[(Ab::VENDETTA, 3), (Ab::NYX_IMPALE, 1)])
            .shard()
            .item(ItemId::DAGON),
        Seat::dire(HeroId::CRYSTAL_MAIDEN)
            .east(350)
            .level(7)
            .learn(Ab::CRYSTAL_NOVA, 3)
            .item(ItemId::HEART),
    ])
    .passive()
    .build();
    s.hero(nyx).talent(TalentSlot::of::<3>());
    s.advance(100.ms());

    s.hero(nyx).cast(Ab::VENDETTA).until_cast();
    s.observe(nyx)
        .ability(Ab::VENDETTA)
        .cooldown
        .assert_in(Interval::data(
            "Shard cuts R3 Vendetta CD 60s -> 50s",
            49.s()..=50.1.s(),
        ));
    s.observe(nyx).move_speed.assert_eq(fx(550));

    // Crystal Nova slow does NOT reduce Shard Vendetta below 550 MS!
    s.hero(cm)
        .cast_on(Ab::CRYSTAL_NOVA, ARENA_WEST)
        .until_cast();
    s.advance(150.ms());
    s.observe(nyx).move_speed.assert_eq(fx(550));

    // Verify L15R 550 Pure damage on CM!
    s.hero(nyx).at(arena_east(220)).hold();
    let m_l15 = s.checkpoint();
    s.hero(nyx).attack(cm);
    s.advance(0.6.s());
    s.hero(nyx).hold();
    s.observe_damage_since(m_l15, cm)
        .by_ability(Ab::VENDETTA)
        .assert_eq(550);

    // Wait 4.2s for Vendetta's 4s Break to expire, then verify casting Dagon ends Vendetta WITHOUT proc or Break!
    s.advance(4.2.s());
    s.observe(cm).broken.assert_false();
    s.hero(nyx)
        .refresh_hero(true, true)
        .cast(Ab::VENDETTA)
        .until_cast();
    s.advance(50.ms());
    s.observe(nyx).has_effect(Ef::NYX_VENDETTA).assert_true();
    s.hero(nyx).use_item_on(ItemId::DAGON, cm).until_cast();
    s.advance(100.ms());
    s.observe(nyx).has_effect(Ef::NYX_VENDETTA).assert_false();
    s.observe(nyx).invisible.assert_false();
    let m_no = s.checkpoint();
    s.hero(nyx).attack(cm);
    s.advance(0.6.s());
    s.hero(nyx).hold();
    s.observe_damage_since(m_no, cm)
        .by_ability(Ab::VENDETTA)
        .assert_eq(0);
    s.observe(cm).broken.assert_false();
}

/// With the Shard, Nyx "is hasted" and the effect reads "Moving at max speed", so Nyx keeps `550` MS
/// under Lion's Hex. Live Dota 7.42a (build 7029) is WRONG here: it gives a flat `+200` MS in place of
/// the haste, and Hex, which lowers the base speed, brings Nyx down to `393`.
///
/// Registered in `tools/valve_quirks.tsv`, with `expect_dota_bug` metadata so live Dota 7029
/// classifies as `xfail`. Control: before the Hex, Nyx moves at `550` MS in both engines.
#[test]
fn vendetta_shard_holds_550_ms_under_lion_hex() {
    let (mut s, [nyx, lion]) = TestServer::arena([
        Seat::rad(HeroId::NYX_ASSASSIN)
            .level(6)
            .learn(Ab::VENDETTA, 1)
            .shard(),
        Seat::dire(HeroId::LION)
            .east(300)
            .level(7)
            .learn(Ab::HEX, 1)
            .item(ItemId::GEM_OF_TRUE_SIGHT),
    ])
    .passive()
    .build();
    s.hero(nyx).cast(Ab::VENDETTA).until_cast();
    s.advance(100.ms());
    s.observe(nyx).move_speed.assert_eq(fx(550));

    s.hero(lion).cast_on(Ab::HEX, nyx).until_cast();
    s.advance(150.ms());
    s.observe(nyx).hexed.assert_true();
    s.observe(nyx)
        .move_speed
        .expect_dota_bug(
            "dota-742a-7029-nyx-shard-vendetta-haste-is-a-flat-bonus",
            "live Dota 7029 adds a flat 200 MS in place of the haste, so Hex slows Nyx to 393 MS",
        )
        .assert_eq(fx(550));
}

/// Vendetta's Break debuff (`modifier_nyx_assassin_vendetta_break`) is removed by a Basic dispel
/// (Lotus Orb). Control: without a dispel, the target stays broken for 4.0s.
#[test]
fn vendetta_break_is_removed_by_basic_dispel() {
    let (mut s, [nyx, wr]) = TestServer::arena([
        Seat::rad(HeroId::NYX_ASSASSIN)
            .level(18)
            .learn(Ab::VENDETTA, 3),
        Seat::dire(HeroId::WINDRUNNER)
            .east(150)
            .item(ItemId::LOTUS_ORB)
            .item(ItemId::HEART)
            .item(ItemId::HEART),
    ])
    .passive()
    .build();

    // Control: Vendetta hit breaks Windranger in both engines.
    s.hero(nyx).cast(Ab::VENDETTA).until_cast();
    s.hero(nyx).attack(wr).until_hit_on(wr);
    s.hero(nyx).stop();
    s.observe(wr).broken.assert_true();

    // Basic dispel (Lotus Orb) clears Vendetta Break immediately.
    s.hero(wr).use_item_on(ItemId::LOTUS_ORB, wr).until_cast();
    s.advance(100.ms());
    s.observe(wr).broken.assert_false();
}

/// Vendetta grants True Strike through Windrun (100% evasion), scales its Pure bonus damage with
/// Kaya & Sange (+10% -> 550 Pure), and keeps a TP Scroll channel alive (`IGNORE_CHANNEL`).
#[test]
fn vendetta_kaya_amp_true_strike_and_ignore_channel_tp() {
    let (mut s, [nyx, wr]) = TestServer::arena([
        Seat::rad(HeroId::NYX_ASSASSIN)
            .level(18)
            .learn(Ab::VENDETTA, 3)
            .item(ItemId::KAYA_AND_SANGE)
            .item(ItemId::TOWN_PORTAL_SCROLL),
        Seat::dire(HeroId::WINDRUNNER)
            .east(150)
            .level(10)
            .learn(Ab::WINDRUN, 4)
            .item(ItemId::HEART)
            .item(ItemId::HEART),
    ])
    .passive()
    .build();
    let rad_fountain = s.fountain_pos(Team::Radiant);

    s.hero(wr).cast(Ab::WINDRUN).until_cast();
    s.hero(nyx).cast(Ab::VENDETTA).until_cast();
    let m_ev = s.checkpoint();
    s.hero(nyx).attack(wr).until_hit_on(wr);
    s.hero(nyx).stop();
    s.observe_damage_since(m_ev, wr)
        .by_ability(Ab::VENDETTA)
        .assert_eq(550);

    s.hero(nyx).refresh_hero(true, true);
    s.hero(nyx)
        .use_item_on(ItemId::TOWN_PORTAL_SCROLL, rad_fountain);
    s.advance(0.6.s());
    s.hero(nyx).cast(Ab::VENDETTA).until_cast();
    s.advance(2.8.s());
    s.observe(nyx).pos.assert_within(
        rad_fountain,
        Interval::data("Vendetta IGNORE_CHANNEL keeps TP alive", fx(0)..=fx(900)),
    );
    s.observe(nyx).invisible.assert_true();
}

#[test]
#[ignore = "pv3 RED: no dispel takes the haste of a Shard Vendetta off"]
fn vendetta_haste_is_taken_off_by_a_basic_dispel() {
    let (mut s, [nyx]) = TestServer::arena([Seat::rad(HeroId::NYX_ASSASSIN)
        .level(18)
        .learn(Ab::VENDETTA, 3)
        .shard()])
    .passive()
    .build();
    s.advance(200.ms());
    s.hero(nyx).cast(Ab::VENDETTA).until_cast();
    s.advance(1.s());
    s.observe(nyx)
        .has_effect(Ef::NYX_VENDETTA_FAST)
        .assert_true();
    s.hero(nyx).dispel(false, true);
    s.advance(100.ms());
    s.observe(nyx).has_effect(Ef::NYX_VENDETTA).assert_true();
    s.observe(nyx)
        .has_effect(Ef::NYX_VENDETTA_FAST)
        .assert_false();
}

/// The attack that breaks Vendetta deals its bonus damage to whatever it strikes, a denied creep too.
#[test]
#[ignore = "pv3 RED: Vendetta's bonus damage strikes a denied creep (live 200 of its 200 health, dotaoss 0)"]
fn vendetta_deals_its_bonus_damage_to_a_denied_creep() {
    let (mut s, [nyx, _foe]) = TestServer::arena([
        Seat::rad(HeroId::NYX_ASSASSIN)
            .level(20)
            .learn(Ab::VENDETTA, 2)
            .passive(),
        Seat::dire(HeroId::SVEN).east(900).passive(),
    ])
    .build();
    let creep = s.spawn_demo_melee_creep(nyx, Team::Radiant, arena_offset(150, 0));
    s.unit(creep).hold().set_vitals(Some(200), None);
    s.hero(nyx)
        .cast(Ab::VENDETTA)
        .until_effect(nyx, Ef::NYX_VENDETTA);
    let mark = s.checkpoint();
    s.hero(nyx).attack(creep);
    s.advance(900.ms());
    s.observe(nyx).has_effect(Ef::NYX_VENDETTA).assert_false();
    s.observe_damage_since(mark, creep)
        .by_ability(Ab::VENDETTA)
        .assert_gt(0);
}
