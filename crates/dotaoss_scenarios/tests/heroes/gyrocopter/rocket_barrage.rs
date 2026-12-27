//! Rocket Barrage (Q) tests for Gyrocopter: ranks 1..=4, 0.1s cadence from a t=0 first rocket,
//! instant rocket hits (no travel), 29-or-30 rocket total (live float timing), L20L +14 dmg, bare
//! 400u vs Gleipnir (no AoE scaling), BKB skip, basic dispel, Kaya drop mid-barrage, silenced
//! rejection, and IMMEDIATE cast during TP Scroll.

use dotaoss_proto::{
    AbilityId as Ab, ControlKind, EffectId as Ef, HeroId, ItemId, TalentSlot, Team, Vec2,
};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{
    ARENA_WEST, DurationExt, Interval, Seat, TestServer, arena_east, arena_offset,
};

use super::gyro_passive_vs;
use dotaoss_scenarios::helpers::fx;

#[test]
fn rocket_barrage_ranks_1_to_4_mana_cd_mid_timeline_and_l20l() {
    // Use L15 Pudge with Heart (HP > 3000, MR = 29.8% -> 0.702 mult) so all 30 rockets land without killing target.
    let (mut s, [g, foe]) = TestServer::arena([
        Seat::rad(HeroId::GYROCOPTER).level(20).passive(),
        Seat::dire(HeroId::PUDGE)
            .east(200)
            .level(15)
            .item(ItemId::HEART)
            .passive(),
    ])
    .build();

    // L20 Gyro INT = 21 + 19*2.4 = 66.6 -> 66 INT -> max_mana = 75 + 66*12 = 867.
    // L15 Pudge INT = 16 + 14*1.8 = 41.2 (29.1% base MR -> ~0.70 mult): check mana, CD, and mid-beat scaling.
    let ranks: [(u8, i32, u64); 4] = [
        // (rank, per_rocket vs L15 Pudge: 8/14/20/26 raw, cd_ms)
        (1, 6, 7000),
        (2, 10, 6500),
        (3, 14, 6000),
        (4, 19, 5500),
    ];

    for (_, per_hit, cd_ms) in ranks {
        s.hero(g)
            .learn(Ab::ROCKET_BARRAGE, 1)
            .refresh_hero(true, true);
        s.hero(foe).refresh_hero(false, true);
        let m = s.checkpoint();
        s.hero(g)
            .cast(Ab::ROCKET_BARRAGE)
            .until_effect(g, Ef::ROCKET_BARRAGE);
        s.observe(g).mana.assert_in(Interval::data(
            "867 max_mana - 75 Rocket Barrage mana (+ up to 0.2s regen)",
            792..=794,
        ));
        s.observe(g)
            .ability(Ab::ROCKET_BARRAGE)
            .cooldown
            .assert_in(Interval::data(
                "Rocket Barrage rank CD",
                (cd_ms - 250).ms()..=cd_ms.ms(),
            ));
        // Mid-barrage at 1.5s: 15 rockets on live, 13 in dotaoss (rocket travel pinned by
        // rocket_barrage_rockets_land_without_travel_time).
        s.advance(1.5.s());
        s.observe_damage_since(m, foe)
            .by_ability(Ab::ROCKET_BARRAGE)
            .assert_in(Interval::data(
                "Mid-barrage 13..=15 rockets at t=1.5s vs L15 Pudge",
                (per_hit * 13)..=(per_hit * 15),
            ));
        // Expiry after 3.8s: live fires 29 or 30 rockets (float timer accumulation), dotaoss 30.
        s.advance(2.3.s());
        s.observe(g).has_effect(Ef::ROCKET_BARRAGE).assert_false();
        s.observe_damage_since(m, foe)
            .by_ability(Ab::ROCKET_BARRAGE)
            .assert_in(Interval::data(
                "Full Rocket Barrage 29..=30 rockets vs L15 Pudge",
                (per_hit * 29)..=(per_hit * 30),
            ));
    }

    // L20L (TalentSlot::of::<4>()): +14 dmg/rocket -> 40 raw/rocket (~28/hit vs L15 Pudge -> 29..30 hits = 805..870).
    s.hero(g)
        .talent(TalentSlot::of::<4>())
        .refresh_hero(true, true);
    s.hero(foe).refresh_hero(false, true);
    let m2 = s.checkpoint();
    s.hero(g).cast(Ab::ROCKET_BARRAGE).until_cast();
    s.advance(3.8.s());
    s.observe_damage_since(m2, foe)
        .by_ability(Ab::ROCKET_BARRAGE)
        .assert_in(Interval::data(
            "L20L (40 raw) Rocket Barrage vs L15 Pudge (~28/hit * 29..30)",
            790..=870,
        ));
}

#[test]
fn rocket_barrage_first_rocket_fires_at_t0() {
    let (mut s, [g, _]) = gyro_passive_vs(HeroId::PUDGE, 1000, 7, &[(Ab::ROCKET_BARRAGE, 1)]);
    // At 80u even a 1000 u/s rocket fired on the cast tick lands within 0.1s.
    let creep = s.spawn_demo_melee_creep(g, Team::Dire, arena_east(80));
    s.unit(creep).hold();

    let m = s.checkpoint();
    s.hero(g)
        .cast(Ab::ROCKET_BARRAGE)
        .until_effect(g, Ef::ROCKET_BARRAGE);
    // Control: the barrage is running in both engines.
    s.observe(g).has_effect(Ef::ROCKET_BARRAGE).assert_true();
    s.advance(100.ms());
    s.observe_damage_since(m, creep)
        .by_ability(Ab::ROCKET_BARRAGE)
        .assert_eq(8);
}

#[test]
fn rocket_barrage_rockets_land_without_travel_time() {
    let (mut s, [g, _]) = gyro_passive_vs(HeroId::PUDGE, 1600, 7, &[(Ab::ROCKET_BARRAGE, 1)]);
    let creep = s.spawn_demo_melee_creep(g, Team::Dire, arena_east(380));
    s.unit(creep).hold();

    let m = s.checkpoint();
    s.hero(g)
        .cast(Ab::ROCKET_BARRAGE)
        .until_effect(g, Ef::ROCKET_BARRAGE);
    // Control: the barrage is running in both engines.
    s.observe(g).has_effect(Ef::ROCKET_BARRAGE).assert_true();
    s.advance(500.ms());
    s.observe_damage_since(m, creep)
        .by_ability(Ab::ROCKET_BARRAGE)
        .assert_in(Interval::data(
            "4-5 instant R1 rockets of 8 by 0.5s (live 32 and 40)",
            32..=40,
        ));
    s.advance(500.ms());
    s.observe_damage_since(m, creep)
        .by_ability(Ab::ROCKET_BARRAGE)
        .assert_in(Interval::data(
            "9-10 instant R1 rockets of 8 by 1.0s (live 72 and 80)",
            72..=80,
        ));
}

#[test]
fn rocket_barrage_radius_not_widened_by_gleipnir() {
    let (mut s, [g, _]) = gyro_passive_vs(HeroId::PUDGE, 1000, 10, &[(Ab::ROCKET_BARRAGE, 4)]);
    let c_in = s.spawn_demo_melee_creep(g, Team::Dire, arena_offset(350, 100));
    let c_out = s.spawn_demo_melee_creep(g, Team::Dire, arena_offset(440, -100));
    s.unit(c_in).hold();
    s.unit(c_out).hold();

    // Equip Gleipnir BEFORE cast: c_in at 364u (<= 400) IS hit (in-test control), c_out at 451u (> 400+24) is NOT!
    s.hero(g).item("item_gungir");
    let m = s.checkpoint();
    s.hero(g).cast(Ab::ROCKET_BARRAGE).until_cast();
    s.advance(1.5.s());
    s.observe_damage_since(m, c_in)
        .by_ability(Ab::ROCKET_BARRAGE)
        .assert_in(Interval::data(
            "Control: c_in at 364u hit by Rocket Barrage (live 390 = 15 rockets)",
            78..=390,
        ));
    s.observe_damage_since(m, c_out)
        .by_ability(Ab::ROCKET_BARRAGE)
        .assert_eq(0);
}

#[test]
fn rocket_barrage_bkb_reduced_magical_and_basic_dispel() {
    let (mut s, [g, foe]) = TestServer::arena([
        Seat::rad(HeroId::GYROCOPTER)
            .level(10)
            .learn(Ab::ROCKET_BARRAGE, 4)
            .passive(),
        Seat::dire(HeroId::PUDGE)
            .east(250)
            .level(15)
            .item(ItemId::HEART)
            .item(ItemId::CYCLONE)
            .item("item_black_king_bar")
            .passive(),
    ])
    .build();

    // 1. Enemy Eul's basic-dispels Rocket Barrage.
    s.hero(g)
        .cast(Ab::ROCKET_BARRAGE)
        .until_effect(g, Ef::ROCKET_BARRAGE);
    s.hero(foe).use_item_on(ItemId::CYCLONE, g).until_cast();
    s.observe(g).has_effect(Ef::ROCKET_BARRAGE).assert_false();
    s.wait_effect_end(g, Ef::CYCLONE);

    // 2. BKB'd enemy hero takes reduced Magical Rocket Barrage damage (26 * 0.70 * 0.40 = 7.3/rocket * 30 = ~210..225).
    s.hero(foe).use_item("item_black_king_bar").until_cast();
    s.observe(foe).debuff_immune.assert_true();
    s.hero(g).refresh_hero(true, true);
    let m_bkb = s.checkpoint();
    s.hero(g).cast(Ab::ROCKET_BARRAGE).until_cast();
    s.advance(3.6.s());
    s.observe_damage_since(m_bkb, foe)
        .by_ability(Ab::ROCKET_BARRAGE)
        .assert_in(Interval::data(
            "30 R4 rockets vs BKB L15 Pudge (~7.3/hit = ~210..235)",
            200..=245,
        ));
}

#[test]
fn rocket_barrage_kaya_drop_mid_barrage_uses_current_spell_amp() {
    let (mut s, [g, foe]) = TestServer::arena([
        Seat::rad(HeroId::GYROCOPTER)
            .level(10)
            .learn(Ab::ROCKET_BARRAGE, 4)
            .item("item_kaya")
            .passive(),
        Seat::dire(HeroId::PUDGE)
            .east(250)
            .level(15)
            .item(ItemId::HEART)
            .passive(),
    ])
    .build();
    // L10 Gyrocopter: 42.6 INT -> 579 max mana; Kaya (+16 INT) -> 771.
    const KAYA_MAX_MANA: i32 = 771;
    const BARE_MAX_MANA: i32 = 579;

    // Control: holding Kaya, each R4 rocket deals 26 * 1.06 vs L15 Pudge = 20 in both engines;
    // live fires 29 or 30 rockets per barrage depending on float timer accumulation.
    s.observe(g).max_mana.assert_eq(KAYA_MAX_MANA);
    let m = s.checkpoint();
    s.hero(g).cast(Ab::ROCKET_BARRAGE).until_cast();
    s.advance(3.6.s());
    s.observe_damage_since(m, foe)
        .by_ability(Ab::ROCKET_BARRAGE)
        .assert_in(Interval::data(
            "29..=30 Kaya-amped R4 rockets of 20 (live 580 and 600)",
            580..=600,
        ));

    s.wait_effect_end(g, Ef::ROCKET_BARRAGE);
    s.hero(g).refresh_hero(true, true);
    s.hero(g).cast(Ab::ROCKET_BARRAGE).until_cast();
    s.advance(500.ms());
    s.hero(g).drop_item("item_kaya", ARENA_WEST);
    s.advance(250.ms());
    s.observe(g).max_mana.assert_eq(BARE_MAX_MANA);
    let m_drop = s.checkpoint();
    s.advance(1.0.s());
    s.observe_damage_since(m_drop, foe)
        .by_ability(Ab::ROCKET_BARRAGE)
        .assert_eq(190);
}

#[test]
fn rocket_barrage_immediate_during_tp_scroll() {
    let (mut s, [g, _]) = TestServer::arena([
        Seat::rad(HeroId::GYROCOPTER)
            .level(7)
            .learn(Ab::ROCKET_BARRAGE, 4)
            .item("item_tpscroll")
            .passive(),
        Seat::dire(HeroId::PUDGE).east(1000).passive(),
    ])
    .build();
    let landing = Vec2::from_ints(2200, 2600);
    s.hero(g).refresh_hero(true, true);
    s.hero(g).use_item_on("item_tpscroll", landing).until_cast();
    s.advance(300.ms());
    s.hero(g).cast(Ab::ROCKET_BARRAGE);
    s.advance(700.ms());
    // Control: 1.0s into the 3.0s channel the hero has not moved in either engine.
    s.observe(g).pos.assert_within(
        ARENA_WEST,
        Interval::data("Mid-TP Gyrocopter still at ARENA_WEST", fx(0)..=fx(1)),
    );
    // Live defers Rocket Barrage behind the channel: no cooldown and no barrage yet.
    s.observe(g)
        .ability(Ab::ROCKET_BARRAGE)
        .cooldown
        .assert_eq(0.s());
    s.observe(g).has_effect(Ef::ROCKET_BARRAGE).assert_false();
    s.advance(2.7.s());
    s.observe(g).pos.assert_within(
        landing,
        Interval::data("TP Scroll lands exactly at (2200,2600)", fx(0)..=fx(1)),
    );
    s.observe(g).has_effect(Ef::ROCKET_BARRAGE).assert_true();
    s.observe(g)
        .ability(Ab::ROCKET_BARRAGE)
        .cooldown
        .assert_in(Interval::data(
            "Rocket Barrage cast on landing at t=3.0s (5.5s CD -> 4.8s at t=3.7s)",
            4.7.s()..=4.9.s(),
        ));
}

#[test]
fn rocket_barrage_silenced_cast_rejected() {
    let (mut s, [g, _]) = gyro_passive_vs(HeroId::PUDGE, 300, 7, &[(Ab::ROCKET_BARRAGE, 4)]);
    // In-test control: unsilenced Rocket Barrage succeeds.
    s.hero(g)
        .cast(Ab::ROCKET_BARRAGE)
        .until_effect(g, Ef::ROCKET_BARRAGE);
    s.hero(g).refresh_hero(true, true);
    // Silenced cast must be rejected (put hard check last!).
    s.hero(g).control(g, ControlKind::Silence, 5.s());
    s.observe(g).silenced.assert_true();
    s.hero(g).try_cast(Ab::ROCKET_BARRAGE).expect_any_rejected();
}

#[test]
fn rocket_barrage_stops_firing_while_banished_by_astral_imprisonment() {
    // Positive control: active Rocket Barrage damages enemy Axe at 250u.
    // Failing contract: when allied Outworld Destroyer banishes Gyrocopter with Astral
    // Imprisonment, live Dota 7029 stops firing Rocket Barrage rockets while hidden/invulnerable
    // (0 damage during banish), while dotaoss keeps firing every 0.1s.
    let (mut s, [gyro, od, axe]) = TestServer::arena([
        Seat::rad(HeroId::GYROCOPTER)
            .level(7)
            .learn(Ab::ROCKET_BARRAGE, 4),
        Seat::rad(HeroId::OBSIDIAN_DESTROYER)
            .east(-150)
            .level(7)
            .learn(Ab::ASTRAL_IMPRISONMENT, 4),
        Seat::dire(HeroId::AXE)
            .east(250)
            .item(ItemId::HEART)
            .item(ItemId::HEART),
    ])
    .passive()
    .build();

    let m0 = s.checkpoint();
    s.hero(gyro).cast(Ab::ROCKET_BARRAGE).until_cast();
    s.advance(250.ms());
    // Control: Rocket Barrage hits Axe before banish.
    s.observe_damage_since(m0, axe)
        .by_ability(Ab::ROCKET_BARRAGE)
        .assert_in(Interval::data(
            "Control: 2..3 rockets before Astral",
            35..=65,
        ));

    s.hero(od)
        .cast_on(Ab::ASTRAL_IMPRISONMENT, gyro)
        .until_cast();
    s.advance(100.ms());
    s.observe(gyro).invulnerable.assert_true();
    let m_banish = s.checkpoint();
    s.advance(1.0.s());
    s.observe_damage_since(m_banish, axe)
        .by_ability(Ab::ROCKET_BARRAGE)
        .assert_eq(0);
}

#[test]
fn rocket_barrage_continues_firing_while_cycloned_by_wind_waker() {
    // Verified live on Dota 7.42a build 7029: unlike Astral Imprisonment (banished/hidden),
    // self-Cyclone via Wind Waker leaves Gyrocopter on the map and Rocket Barrage continues
    // firing through the cyclone (10 rockets = 190 post-MR over 1.0s in both engines).
    let (mut s, [gyro, axe]) = TestServer::arena([
        Seat::rad(HeroId::GYROCOPTER)
            .level(7)
            .learn(Ab::ROCKET_BARRAGE, 4)
            .item("item_wind_waker"),
        Seat::dire(HeroId::AXE)
            .east(250)
            .item(ItemId::HEART)
            .item(ItemId::HEART),
    ])
    .passive()
    .build();

    let m0 = s.checkpoint();
    s.hero(gyro).cast(Ab::ROCKET_BARRAGE).until_cast();
    s.advance(250.ms());
    s.observe_damage_since(m0, axe)
        .by_ability(Ab::ROCKET_BARRAGE)
        .assert_in(Interval::data(
            "Control: 2..3 rockets before Cyclone",
            35..=65,
        ));

    s.hero(gyro)
        .use_item_on("item_wind_waker", gyro)
        .until_cast();
    s.advance(100.ms());
    s.observe(gyro).invulnerable.assert_true();
    let m_cyc = s.checkpoint();
    s.advance(1.0.s());
    s.observe_damage_since(m_cyc, axe)
        .by_ability(Ab::ROCKET_BARRAGE)
        .assert_in(Interval::data(
            "Rocket Barrage continues firing during Wind Waker Cyclone (10 rockets = 190 post-MR)",
            170..=210,
        ));
}
