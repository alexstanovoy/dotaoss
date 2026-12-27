//! Eclipse (R) tests for Luna: ranks 1..=3 mana/CD/beams/5-hit cap/duration, L20R -40s CD,
//! inflictor attribution (`luna_lucent_beam` live vs `luna_eclipse` dotaoss), Scepter ally &
//! ground cast (18-hit cap, 0.3s interval, stops on Luna death/Aegis), BKB reduced damage,
//! Kaya drop dynamic spell amp, Refresher stacking double Eclipse, and casting without Lucent Beam.

use dotaoss_proto::{AbilityId as Ab, DamageKind, EffectId as Ef, HeroId, ItemId, TalentSlot};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{DurationExt, Interval, Seat, TestServer, arena_east};

#[test]
fn eclipse_ranks_1_to_3_mana_cd_5_hit_cap_and_l20r() {
    let (mut s, [luna, foe]) = TestServer::arena([
        Seat::rad(HeroId::LUNA)
            .level(20)
            .learn(Ab::LUCENT_BEAM, 4)
            .passive(),
        Seat::dire(HeroId::PUDGE)
            .east(350)
            .level(15)
            .items([ItemId::HEART; 2])
            .passive(),
    ])
    .day()
    .build();

    // L20 Luna INT = 59 -> max_mana = 75 + 59*12 = 783.
    // L15 Pudge (30% MR): each R4 Lucent Beam = 300 * 0.70 = 210 -> 5 hits = 1050.
    // R1 (6 beams, 150 mana, 105s CD), R2 (9 beams, 200 mana, 105s CD), R3 + L20R (12 beams, 250 mana, 65s CD).
    for (mana, with_l20r, cd_secs) in [(150, false, 105u64), (200, false, 105), (250, true, 65)] {
        s.hero(luna).learn(Ab::ECLIPSE, 1);
        if with_l20r {
            s.hero(luna).talent(TalentSlot::of::<5>());
        }
        s.hero(luna).refresh_hero(true, true);
        let m = s.checkpoint();
        s.hero(luna).cast(Ab::ECLIPSE).until_cast();
        s.observe(luna).has_effect(Ef::ECLIPSE).assert_true();
        s.observe(foe).stunned.assert_false();
        s.observe(luna).mana.assert_in(Interval::data(
            "783 max_mana - Eclipse mana (+ up to 0.3s regen)",
            (783 - mana)..=(783 - mana + 2),
        ));
        s.observe(luna)
            .ability(Ab::ECLIPSE)
            .cooldown
            .assert_in(Interval::data(
                "Eclipse rank CD",
                (cd_secs * 1000 - 350).ms()..=(cd_secs * 1000).ms(),
            ));
        // Mid-beat read at t=0.9s: 2 beams have struck (t=0 and t=0.6s -> 420 dmg).
        s.advance(900.ms());
        s.observe_damage_since(m, foe)
            .total()
            .assert_in(Interval::data("2 Eclipse beams by t=0.9s (420)", 418..=422));
        // Wait 6.6s more (total 7.5s > R3 7.2s): Eclipse expires, target capped at 5 hits = 1050.
        s.advance(6.6.s());
        s.observe(luna).has_effect(Ef::ECLIPSE).assert_false();
        s.observe_damage_since(m, foe)
            .total()
            .assert_in(Interval::data(
                "Single target capped at 5 Eclipse beams (1050)",
                1045..=1055,
            ));
    }
}

#[test]
fn eclipse_damage_attributed_to_lucent_beam_inflictor() {
    let (mut s, [luna, foe]) = TestServer::arena([
        Seat::rad(HeroId::LUNA)
            .level(18)
            .skills(&[(Ab::LUCENT_BEAM, 4), (Ab::ECLIPSE, 1)])
            .passive(),
        Seat::dire(HeroId::PUDGE)
            .east(350)
            .level(15)
            .items([ItemId::HEART; 2])
            .passive(),
    ])
    .day()
    .build();

    let m = s.checkpoint();
    s.hero(luna).cast(Ab::ECLIPSE).until_cast();
    s.advance(4.0.s());
    // Control: total damage is 1050 in both engines.
    s.observe_damage_since(m, foe)
        .total()
        .assert_in(Interval::data(
            "Control: 5 Eclipse beams total 1050",
            1045..=1055,
        ));
    // Live Dota 7029 inflictor is luna_lucent_beam (not luna_eclipse).
    s.observe_damage_since(m, foe)
        .by_ability(Ab::LUCENT_BEAM)
        .assert_in(Interval::data(
            "Eclipse beam damage attributed to luna_lucent_beam (1050)",
            1045..=1055,
        ));
    s.observe_damage_since(m, foe)
        .by_ability(Ab::ECLIPSE)
        .assert_eq(0);
}

#[test]
fn eclipse_scepter_ally_ground_18_hit_cap_and_bkb() {
    let (mut s, [luna, ally, foe]) = TestServer::arena([
        Seat::rad(HeroId::LUNA)
            .level(18)
            .skills(&[(Ab::LUCENT_BEAM, 4), (Ab::ECLIPSE, 3)])
            .scepter()
            .passive(),
        Seat::rad(HeroId::SVEN).east(350).passive(),
        Seat::dire(HeroId::PUDGE)
            .east(500)
            .level(20)
            .items([ItemId::HEART; 4])
            .item("item_black_king_bar")
            .passive(),
    ])
    .day()
    .build();

    // 1. Scepter ally-targeted R3 Eclipse on Sven lands 18 beams at 0.3s intervals (~207 * 18 = 3726).
    let m_ally = s.checkpoint();
    s.hero(luna)
        .cast_on(Ab::ECLIPSE, ally)
        .until_effect(ally, Ef::ECLIPSE);
    // Mid-beat at t=1.05s (clearly past t=0.9s 4th beam, before t=1.2s 5th beam -> 4 * 207 = 828).
    s.advance(1050.ms());
    s.observe_damage_since(m_ally, foe)
        .total()
        .assert_in(Interval::data(
            "Scepter ally Eclipse 4 beams by t=1.05s (~828)",
            815..=845,
        ));
    s.advance(5.2.s());
    s.observe_damage_since(m_ally, foe)
        .total()
        .assert_in(Interval::data(
            "Scepter ally R3 Eclipse lands all 18 beams (~3726)",
            3680..=3780,
        ));

    // 2. Scepter ground cast vs BKB enemy: Eclipse strikes BKB enemy for 40% magical damage (~83/beam).
    s.hero(foe).refresh_hero(true, true);
    s.hero(foe).use_item("item_black_king_bar").until_cast();
    s.observe(foe).debuff_immune.assert_true();
    s.hero(luna).refresh_hero(true, true);
    let m_bkb = s.checkpoint();
    s.hero(luna)
        .cast_on(Ab::ECLIPSE, arena_east(500))
        .until_cast();
    // Between the beam at 1.2s and the one at 1.5s.
    s.advance(1350.ms());
    s.observe_damage_since(m_bkb, foe)
        .total()
        .assert_in(Interval::data(
            "Scepter ground Eclipse vs BKB enemy: 5 beams of 83",
            413..=417,
        ));
}

#[test]
fn eclipse_scepter_ground_stops_when_luna_dies() {
    let (mut s, [luna, foe]) = TestServer::arena([
        Seat::rad(HeroId::LUNA)
            .level(18)
            .skills(&[(Ab::LUCENT_BEAM, 4), (Ab::ECLIPSE, 3)])
            .scepter()
            .item("item_aegis")
            .passive(),
        Seat::dire(HeroId::PUDGE)
            .east(1200)
            .level(20)
            .items([ItemId::HEART; 4])
            .passive(),
    ])
    .day()
    .build();

    let m = s.checkpoint();
    s.hero(luna)
        .cast_on(Ab::ECLIPSE, arena_east(1200))
        .until_cast();
    // Control: by t=0.4s (before Luna dies), 2 beams have struck (~414) in both engines.
    s.advance(400.ms());
    s.observe_damage_since(m, foe)
        .total()
        .assert_in(Interval::data(
            "Control: 2 beams hit before death at t=0.4s (414)",
            405..=425,
        ));
    // Kill Luna (triggers Aegis): live Dota 7029 stops remaining Eclipse beams immediately.
    s.set_hp(luna, 50);
    s.hero(foe).damage_on(luna, 200, DamageKind::Pure);
    s.advance(5.5.s());
    s.observe(luna).alive.assert_true();
    s.observe_damage_since(m, foe)
        .total()
        .assert_in(Interval::data(
            "Scepter ground Eclipse stops when Luna dies (act=414 vs dotaoss ~3726)",
            405..=425,
        ));
}

#[test]
fn eclipse_kaya_drop_evaluates_spell_amp_dynamically() {
    let (mut s, [luna, foe]) = TestServer::arena([
        Seat::rad(HeroId::LUNA)
            .level(18)
            .skills(&[(Ab::LUCENT_BEAM, 4), (Ab::ECLIPSE, 1)])
            .item("item_kaya")
            .passive(),
        Seat::dire(HeroId::PUDGE)
            .east(350)
            .level(15)
            .items([ItemId::HEART; 2])
            .passive(),
    ])
    .day()
    .build();

    // Beam 1 hits with Kaya (223); drop Kaya at t=0.2s -> beams 2..5 hit un-amped (4*210 = 840) -> 1063!
    let m_drop = s.checkpoint();
    s.hero(luna).cast(Ab::ECLIPSE).until_cast();
    s.advance(200.ms());
    s.hero(luna).drop_item("item_kaya", arena_east(0));
    s.advance(3.6.s());
    s.observe_damage_since(m_drop, foe)
        .total()
        .assert_in(Interval::data(
            "R1 Eclipse 5 hits with Kaya dropped after beam 1 (223 + 4*210 = 1063)",
            1058..=1068,
        ));
}

#[test]
fn eclipse_refresher_double_cast_stacks_both_eclipses() {
    let (mut s, [luna, foe]) = TestServer::arena([
        Seat::rad(HeroId::LUNA)
            .level(18)
            .skills(&[(Ab::LUCENT_BEAM, 4), (Ab::ECLIPSE, 1)])
            .item("item_refresher")
            .passive(),
        Seat::dire(HeroId::PUDGE)
            .east(350)
            .level(15)
            .items([ItemId::HEART; 2])
            .passive(),
    ])
    .day()
    .build();

    // Control: single R1 Eclipse deals 5 * 210 = 1050.
    let m_ctrl = s.checkpoint();
    s.hero(luna).cast(Ab::ECLIPSE).until_cast();
    s.advance(3.8.s());
    s.observe_damage_since(m_ctrl, foe)
        .total()
        .assert_in(Interval::data(
            "Control: single R1 Eclipse deals 1050",
            1045..=1055,
        ));

    // Refresher double Eclipse: both instances run concurrently (10 beams = 2100 live vs 7 beams = 1470 dotaoss).
    s.hero(foe).refresh_hero(true, true);
    s.hero(luna).refresh_hero(true, true);
    let m_ref = s.checkpoint();
    s.hero(luna).cast(Ab::ECLIPSE).until_cast();
    s.advance(300.ms());
    s.hero(luna).use_item("item_refresher").until_cast();
    s.hero(luna).cast(Ab::ECLIPSE).until_cast();
    s.advance(4.2.s());
    s.observe_damage_since(m_ref, foe)
        .total()
        .assert_in(Interval::data(
            "Refresher double R1 Eclipse stacks to 10 beams (2100 live vs 1470 dotaoss)",
            2090..=2110,
        ));
}

#[test]
fn eclipse_casts_without_lucent_beam() {
    let (mut s, [luna, _axe]) = TestServer::arena([
        Seat::rad(HeroId::LUNA)
            .level(18)
            .learn(Ab::ECLIPSE, 3)
            .passive(),
        Seat::dire(HeroId::AXE).east(240).passive(),
    ])
    .day()
    .build();

    // L18 Luna INT = 55 -> max_mana = 75 + 55*12 = 735.
    s.observe(luna).ability(Ab::LUCENT_BEAM).level.assert_eq(0);
    s.observe(luna).mana.assert_eq(735);
    s.hero(luna).try_cast(Ab::ECLIPSE).allow_rejected();
    s.advance(1.s());
    s.observe(luna).mana.assert_in(Interval::data(
        "L18 Luna 735 - 250 R3 Eclipse mana (+1s regen)",
        485..=492,
    ));
    s.observe(luna)
        .ability(Ab::ECLIPSE)
        .cooldown
        .assert_in(Interval::data(
            "R3 Eclipse 105s CD (~104.5s left)",
            103.8.s()..=105.0.s(),
        ));
}

#[test]
fn eclipse_scepter_ally_continues_when_luna_dies() {
    let (mut s, [luna, ally, foe]) = TestServer::arena([
        Seat::rad(HeroId::LUNA)
            .level(18)
            .skills(&[(Ab::LUCENT_BEAM, 4), (Ab::ECLIPSE, 3)])
            .scepter()
            .passive(),
        Seat::rad(HeroId::SVEN).east(400).passive(),
        Seat::dire(HeroId::PUDGE)
            .east(550)
            .level(20)
            .items([ItemId::HEART; 4])
            .passive(),
    ])
    .day()
    .build();

    let m = s.checkpoint();
    s.hero(luna)
        .cast_on(Ab::ECLIPSE, ally)
        .until_effect(ally, Ef::ECLIPSE);
    // Control: by t=0.4s (before Luna dies), 2 beams have struck (~414).
    s.advance(400.ms());
    s.observe_damage_since(m, foe)
        .total()
        .assert_in(Interval::data(
            "Control: 2 ally-Eclipse beams hit before Luna dies (~414)",
            405..=425,
        ));
    // Kill Luna while ally Sven lives: unlike ground Eclipse, ally-hosted Eclipse keeps firing all 18 beams (~3726).
    s.set_hp(luna, 50);
    s.hero(foe).damage_on(luna, 200, DamageKind::Pure);
    s.advance(5.5.s());
    s.observe(luna).alive.assert_false();
    s.observe(ally).alive.assert_true();
    s.observe_damage_since(m, foe)
        .total()
        .assert_in(Interval::data(
            "Scepter ally Eclipse continues firing all 18 beams after Luna dies (~3726)",
            3680..=3780,
        ));
}

#[test]
fn eclipse_gleipnir_widens_beam_radius() {
    // Bare Eclipse radius = 675 (+24 hull = 699u); foe at east(715) is outside bare, inside Gleipnir (+60/+75).
    let (mut s, [luna, foe]) = TestServer::arena([
        Seat::rad(HeroId::LUNA)
            .level(18)
            .skills(&[(Ab::LUCENT_BEAM, 4), (Ab::ECLIPSE, 1)])
            .passive(),
        Seat::dire(HeroId::LINA)
            .east(715)
            .level(15)
            .items([ItemId::HEART; 2])
            .passive(),
    ])
    .day()
    .build();

    // Control: without Gleipnir, Eclipse deals 0 damage to Lina at 715u.
    let m_bare = s.checkpoint();
    s.hero(luna).cast(Ab::ECLIPSE).until_cast();
    s.advance(3.8.s());
    s.observe_damage_since(m_bare, foe).total().assert_eq(0);

    // With Gleipnir, Eclipse widens and strikes Lina at 715u for 5 beams (~995).
    s.hero(luna).item("item_gungir").refresh_hero(true, true);
    let m_gl = s.checkpoint();
    s.hero(luna).cast(Ab::ECLIPSE).until_cast();
    s.advance(3.8.s());
    s.observe_damage_since(m_gl, foe)
        .total()
        .assert_in(Interval::data(
            "Gleipnir widens Eclipse to hit Lina at 715u (5 beams ~995)",
            950..=1050,
        ));
}
