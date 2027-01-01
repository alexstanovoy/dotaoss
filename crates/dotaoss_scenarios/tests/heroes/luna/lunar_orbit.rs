//! Lunar Orbit (W) tests for Luna: ranks 1..=4 incoming damage reduction, mana/CD/duration,
//! Pipe barrier absorption order (live applies barrier BEFORE Lunar Orbit DR), Shard (+10% DR,
//! +20% MS), L15R (+1 glaive) + L20L (+50% speed & collision damage), undispellable, BKB-piercing
//! physical collision, Gleipnir immunity, revolving glaive t=0 expansion, and IMMEDIATE mid-TP.

use dotaoss_proto::{
    AbilityId as Ab, CreepTier, DamageKind, EffectId as Ef, HeroId, ItemId, TalentSlot, Team,
    UnitKind, Vec2,
};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{ARENA_WEST, DurationExt, Interval, Seat, TestServer, arena_east};

use dotaoss_scenarios::helpers::{arena_passive, fx, rad};

#[test]
fn lunar_orbit_ranks_1_to_4_dr_shard_undispellable_and_bkb() {
    let (mut s, [luna, foe]) = TestServer::arena([
        Seat::rad(HeroId::LUNA).level(15).passive(),
        Seat::dire(HeroId::PUDGE)
            .east(220)
            .level(15)
            .item(ItemId::HEART)
            .item(ItemId::CYCLONE)
            .item("item_black_king_bar")
            .passive(),
    ])
    .build();

    // L15 Luna INT = 49 -> max_mana = 663.
    // Wait for prior Lunar Orbit to expire before each rank so live refreshes DR cleanly!
    // Incoming Pure 200 dmg with DR 8/12/16/20% -> 184/176/168/160.
    for (mana, cd_secs, exp_taken) in [
        (65, 40u64, 184),
        (70, 35, 176),
        (75, 30, 168),
        (80, 25, 160),
    ] {
        s.hero(luna)
            .learn(Ab::LUNAR_ORBIT, 1)
            .refresh_hero(true, true);
        s.hero(luna)
            .cast(Ab::LUNAR_ORBIT)
            .until_effect(luna, Ef::LUNAR_ORBIT);
        s.observe(luna).mana.assert_in(Interval::data(
            "663 max_mana - Lunar Orbit mana (+ up to 0.2s regen)",
            (663 - mana)..=(663 - mana + 2),
        ));
        s.observe(luna)
            .ability(Ab::LUNAR_ORBIT)
            .cooldown
            .assert_in(Interval::data(
                "Lunar Orbit rank CD",
                (cd_secs * 1000 - 300).ms()..=(cd_secs * 1000).ms(),
            ));
        let m_pure = s.checkpoint();
        s.hero(foe).damage_on(luna, 200, DamageKind::Pure);
        s.observe_damage_since(m_pure, luna)
            .total()
            .assert_in(Interval::data(
                "200 Pure reduced by Lunar Orbit DR",
                (exp_taken - 1)..=(exp_taken + 1),
            ));
        s.wait_effect_end(luna, Ef::LUNAR_ORBIT);
    }

    // Undispellable: survives enemy Eul's Cyclone.
    s.hero(luna).refresh_hero(true, true);
    s.hero(luna)
        .cast(Ab::LUNAR_ORBIT)
        .until_effect(luna, Ef::LUNAR_ORBIT);
    s.hero(foe).use_item_on(ItemId::CYCLONE, luna).until_cast();
    s.wait_effect_end(luna, Ef::CYCLONE);
    s.observe(luna).has_effect(Ef::LUNAR_ORBIT).assert_true();
    s.wait_effect_end(luna, Ef::LUNAR_ORBIT);

    // Shard (+10% DR -> 30%, 200 Pure -> 140; +20% MS -> 325 * 1.20 = 390) + BKB-piercing physical glaives.
    s.hero(luna).shard().refresh_hero(true, true);
    s.hero(foe).use_item("item_black_king_bar").until_cast();
    s.observe(foe).debuff_immune.assert_true();

    let m_bkb = s.checkpoint();
    s.hero(luna)
        .cast(Ab::LUNAR_ORBIT)
        .until_effect(luna, Ef::LUNAR_ORBIT);
    s.observe(luna).move_speed.assert_eq(fx(390));
    let m_s_pure = s.checkpoint();
    s.hero(foe).damage_on(luna, 200, DamageKind::Pure);
    s.observe_damage_since(m_s_pure, luna)
        .total()
        .assert_in(Interval::data(
            "200 Pure reduced by Shard 30% DR = 140",
            139..=141,
        ));

    s.advance(2.2.s());
    s.observe_damage_since(m_bkb, foe)
        .by_ability(Ab::LUNAR_ORBIT)
        .assert_in(Interval::data(
            "Physical glaives pierce BKB over 2.2s (live 54 and 76; dotaoss 190, damage gap pinned by lunar_orbit_full_duration_damage_vs_pudge_at_225)",
            40..=200,
        ));
}

#[test]
fn lunar_orbit_pipe_barrier_absorbs_before_damage_reduction() {
    let (mut s, [luna, foe]) = TestServer::arena([
        Seat::rad(HeroId::LUNA)
            .level(15)
            .learn(Ab::LUNAR_ORBIT, 4)
            .item("item_pipe")
            .passive(),
        Seat::dire(HeroId::PUDGE).east(400).passive(),
    ])
    .build();

    // In-test control: 200 Pure with R4 Lunar Orbit 20% DR takes 160 in both engines.
    s.hero(luna)
        .cast(Ab::LUNAR_ORBIT)
        .until_effect(luna, Ef::LUNAR_ORBIT);
    let m_ctrl = s.checkpoint();
    s.hero(foe).damage_on(luna, 200, DamageKind::Pure);
    s.observe_damage_since(m_ctrl, luna)
        .total()
        .assert_in(Interval::data(
            "Control: R4 Lunar Orbit 20% DR on 200 Pure = 160",
            159..=161,
        ));
    s.wait_effect_end(luna, Ef::LUNAR_ORBIT);

    // Pipe barrier (425) trimmed by 400 Magical (MR 49.36% -> 202.56 absorbed, 222.44 left).
    // 900 Magical (455.76 after MR): live (455.76 - 222.44)*0.80 = 187, not 455.76*0.80 - 222.44 = 143.
    s.hero(luna).refresh_hero(true, true);
    s.hero(luna).use_item("item_pipe").until_cast();
    s.hero(foe).damage_on(luna, 400, DamageKind::Magical);
    s.hero(luna)
        .cast(Ab::LUNAR_ORBIT)
        .until_effect(luna, Ef::LUNAR_ORBIT);
    let m_pipe = s.checkpoint();
    s.hero(foe).damage_on(luna, 900, DamageKind::Magical);
    s.observe_damage_since(m_pipe, luna)
        .total()
        .assert_in(Interval::data(
            "Pipe barrier absorbs before Lunar Orbit 20% DR -> 187",
            184..=190,
        ));
}

#[test]
fn lunar_orbit_gleipnir_ignored_and_talents_boost_damage() {
    let (mut s, [luna, foe_in, foe_out]) = TestServer::arena([
        Seat::rad(HeroId::LUNA)
            .level(20)
            .learn(Ab::LUNAR_ORBIT, 4)
            .item("item_gungir")
            .passive(),
        Seat::dire(HeroId::PUDGE)
            .east(225)
            .level(15)
            .item(ItemId::HEART)
            .passive(),
        Seat::dire(HeroId::PUDGE)
            .east(480)
            .level(15)
            .item(ItemId::HEART)
            .passive(),
    ])
    .build();

    // Over 3.0s, foe_in at 225u is hit repeatedly while foe_out at 480u takes 0 (Gleipnir ignored).
    let m0 = s.checkpoint();
    s.hero(luna)
        .cast(Ab::LUNAR_ORBIT)
        .until_effect(luna, Ef::LUNAR_ORBIT);
    s.advance(3.0.s());
    s.observe_damage_since(m0, foe_in)
        .by_ability(Ab::LUNAR_ORBIT)
        .assert_in(Interval::data(
            "Lunar Orbit hits foe at 225u over 3.0s (live 91-150 across runs; dotaoss 282, gap pinned by lunar_orbit_full_duration_damage_vs_pudge_at_225)",
            85..=290,
        ));
    s.observe_damage_since(m0, foe_out)
        .by_ability(Ab::LUNAR_ORBIT)
        .assert_eq(0);

    // L15R (+1 glaive) + L20L (+50% speed & collision damage) boosts 2.5s damage.
    s.wait_effect_end(luna, Ef::LUNAR_ORBIT);
    s.hero(luna)
        .talent(TalentSlot::of::<3>())
        .talent(TalentSlot::of::<4>())
        .refresh_hero(true, true);
    let m_tal = s.checkpoint();
    s.hero(luna)
        .cast(Ab::LUNAR_ORBIT)
        .until_effect(luna, Ef::LUNAR_ORBIT);
    s.advance(2.5.s());
    s.observe_damage_since(m_tal, foe_in)
        .by_ability(Ab::LUNAR_ORBIT)
        .assert_in(Interval::data(
            "L15R+L20L Lunar Orbit damage over 2.5s (live 302-322; dotaoss 621, gap pinned by lunar_orbit_full_duration_damage_vs_pudge_at_225)",
            240..=630,
        ));
}

#[test]
fn lunar_orbit_t0_no_instant_damage_until_glaives_expand() {
    let (mut s, [luna, foe]) = TestServer::arena([
        Seat::rad(HeroId::LUNA)
            .level(20)
            .learn(Ab::LUNAR_ORBIT, 4)
            .passive(),
        Seat::dire(HeroId::PUDGE)
            .east(225)
            .level(15)
            .item(ItemId::HEART)
            .passive(),
    ])
    .build();

    let m0 = s.checkpoint();
    s.hero(luna)
        .cast(Ab::LUNAR_ORBIT)
        .until_effect(luna, Ef::LUNAR_ORBIT);
    s.advance(70.ms());
    // At t=0.07s glaives have not yet reached 225u on live 7029 (act=0 vs dotaoss got=47).
    s.observe_damage_since(m0, foe)
        .by_ability(Ab::LUNAR_ORBIT)
        .assert_eq(0);
    // In-test positive control: after 3.0s glaives have hit foe cleanly in both engines.
    s.advance(3.0.s());
    s.observe_damage_since(m0, foe)
        .by_ability(Ab::LUNAR_ORBIT)
        .assert_in(Interval::data(
            "Control: Lunar Orbit damages foe at 225u over 3.07s (live 91-150 across runs; dotaoss 282)",
            85..=290,
        ));
}

#[test]
fn lunar_orbit_immediate_during_tp_scroll() {
    let (mut s, [luna, _]) = TestServer::arena([
        Seat::rad(HeroId::LUNA)
            .level(7)
            .learn(Ab::LUNAR_ORBIT, 4)
            .item("item_tpscroll")
            .passive(),
        Seat::dire(HeroId::PUDGE).east(1000).passive(),
    ])
    .build();
    let landing = Vec2::from_ints(2200, 2600);
    s.hero(luna).refresh_hero(true, true);
    s.hero(luna)
        .use_item_on("item_tpscroll", landing)
        .until_cast();
    s.advance(300.ms());
    s.hero(luna).cast(Ab::LUNAR_ORBIT);
    s.advance(700.ms());
    // Control: 1.0s into the 3.0s channel the hero has not moved in either engine.
    s.observe(luna).pos.assert_within(
        ARENA_WEST,
        Interval::data("Mid-TP Luna still at ARENA_WEST", fx(0)..=fx(1)),
    );
    // Live defers Lunar Orbit behind the channel: no cooldown and no orbit yet.
    s.observe(luna)
        .ability(Ab::LUNAR_ORBIT)
        .cooldown
        .assert_eq(0.s());
    s.observe(luna).has_effect(Ef::LUNAR_ORBIT).assert_false();
    s.advance(2.7.s());
    s.observe(luna).pos.assert_within(
        landing,
        Interval::data("TP Scroll lands exactly at (2200,2600)", fx(0)..=fx(1)),
    );
    s.observe(luna).has_effect(Ef::LUNAR_ORBIT).assert_true();
    s.observe(luna)
        .ability(Ab::LUNAR_ORBIT)
        .cooldown
        .assert_in(Interval::data(
            "Lunar Orbit cast on landing at t=3.0s (25s CD -> 24.3s at t=3.7s)",
            24.2.s()..=24.4.s(),
        ));
}

#[test]
fn lunar_orbit_full_duration_damage_vs_pudge_at_225() {
    let (mut s, [luna, foe]) = TestServer::arena([
        Seat::rad(HeroId::LUNA)
            .level(20)
            .learn(Ab::LUNAR_ORBIT, 4)
            .passive(),
        Seat::dire(HeroId::PUDGE)
            .east(225)
            .level(15)
            .item(ItemId::HEART)
            .passive(),
    ])
    .build();
    // The glaives deal a share of Luna's whole attack damage, and the oracle's Luna has none of
    // her own Lunar Blessing's. Break takes it off her in both engines, and leaves the orbit.
    s.break_passives(luna, 10.s());
    let m = s.checkpoint();
    s.hero(luna)
        .cast(Ab::LUNAR_ORBIT)
        .until_effect(luna, Ef::LUNAR_ORBIT);
    s.advance(8.2.s());
    // Control: the 8s R4 orbit is over in both engines.
    s.observe(luna).has_effect(Ef::LUNAR_ORBIT).assert_false();
    s.observe_damage_since(m, foe)
        .by_ability(Ab::LUNAR_ORBIT)
        .assert_in(Interval::data(
            "Full R4 Lunar Orbit vs L15 Pudge at 225u (live 286 and 321)",
            260..=350,
        ));
}

#[test]
fn lunar_orbit_refresher_recast_refreshes_rather_than_stacks() {
    let (mut s, [luna, foe]) = TestServer::arena([
        Seat::rad(HeroId::LUNA)
            .level(20)
            .learn(Ab::LUNAR_ORBIT, 4)
            .item("item_refresher")
            .passive(),
        Seat::dire(HeroId::PUDGE)
            .east(225)
            .level(15)
            .items([ItemId::HEART; 2])
            .passive(),
    ])
    .build();

    // Break Lunar Blessing so both engines use identical Luna attack damage.
    s.break_passives(luna, 22.s());

    // Control: single R4 Lunar Orbit deals ~286..350 over 8.2s.
    let m_one = s.checkpoint();
    s.hero(luna)
        .cast(Ab::LUNAR_ORBIT)
        .until_effect(luna, Ef::LUNAR_ORBIT);
    s.advance(8.2.s());
    s.observe_damage_since(m_one, foe)
        .by_ability(Ab::LUNAR_ORBIT)
        .assert_in(Interval::data(
            "Control: single R4 Lunar Orbit (~313..343)",
            260..=380,
        ));

    // Recasting immediately via Refresher Orb refreshes the ring rather than stacking a second ring.
    s.hero(luna).refresh_hero(true, true);
    let m_two = s.checkpoint();
    s.hero(luna)
        .cast(Ab::LUNAR_ORBIT)
        .until_effect(luna, Ef::LUNAR_ORBIT);
    s.hero(luna).use_item("item_refresher").until_cast();
    s.hero(luna).cast(Ab::LUNAR_ORBIT).until_cast();
    s.advance(8.4.s());
    s.observe_damage_since(m_two, foe)
        .by_ability(Ab::LUNAR_ORBIT)
        .assert_in(Interval::data(
            "Refresher recast refreshes single Lunar Orbit ring (~325..345)",
            260..=380,
        ));
}

/// 40% of 143 is 57.2, and a siege creep takes half of what a hero's attack deals.
#[test]
#[ignore = "pv3 RED: a glaive of Lunar Orbit deals a siege creep twice what it should"]
fn lunar_orbit_deals_a_siege_creep_half_as_a_hero_attack_does() {
    let (mut s, [luna, _foe]) = arena_passive([
        rad(
            HeroId::LUNA,
            18,
            &[(Ab::LUNAR_ORBIT, 4), (Ab::LUCENT_BEAM, 1)],
        ),
        Seat::dire(HeroId::AXE).east(2500),
    ]);
    let siege = s.spawn_demo_lane_creep(
        luna,
        Team::Dire,
        UnitKind::CreepSiege,
        CreepTier::Mega,
        arena_east(225),
    );
    s.unit(siege).root_self(20.s()).disarm_self(20.s());
    s.advance(100.ms());
    // Control: Luna's own attack of 143 is halved.
    s.observe(luna).attack_damage.assert_eq(143);
    let attack = s.checkpoint();
    s.hero(luna).attack(siege).until_hit_on(siege);
    s.hero(luna).stop();
    s.observe_damage_since(attack, siege)
        .assert_in(Interval::data("half of 140..=147", 69..=74));

    let orbit = s.checkpoint();
    s.hero(luna)
        .cast(Ab::LUNAR_ORBIT)
        .until_effect(luna, Ef::LUNAR_ORBIT);
    s.advance(700.ms());
    s.observe_damage_since(orbit, siege)
        .assert_in(Interval::data("half of one glaive's 57.2", 28..=30));
}

#[test]
#[ignore = "pv3 RED: the glaives of Lunar Orbit heal Luna by her spell lifesteal"]
fn lunar_orbit_gives_no_spell_lifesteal() {
    let (mut s, [luna, lina]) = arena_passive([
        rad(
            HeroId::LUNA,
            18,
            &[(Ab::LUNAR_ORBIT, 4), (Ab::LUCENT_BEAM, 4)],
        )
        .item("item_voodoo_mask"),
        Seat::dire(HeroId::LINA)
            .east(225)
            .level(18)
            .items(["item_heart"; 4]),
    ]);
    // Control: Lucent Beam heals by it, more than regeneration could.
    s.set_hp(luna, 500);
    s.hero(luna).cast_on(Ab::LUCENT_BEAM, lina).until_cast();
    s.advance(100.ms());
    s.observe(luna).hp.assert_ge(520);

    s.set_hp(luna, 500);
    let orbit = s.checkpoint();
    s.hero(luna)
        .cast(Ab::LUNAR_ORBIT)
        .until_effect(luna, Ef::LUNAR_ORBIT);
    s.advance(3.s());
    s.observe_damage_since(orbit, lina).assert_gt(100);
    s.observe(luna).hp.assert_in(Interval::data(
        "500 and three seconds of about 6 regeneration",
        515..=522,
    ));
}
