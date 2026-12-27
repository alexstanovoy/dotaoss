//! Section C: W — Gust (`drow_ranger_wave_of_silence`).

use dotaoss_scenarios::Build as _;
use std::time::Duration;

use dotaoss_proto::{AbilityId as Ab, EffectId as Ef, HeroId, ItemId, TalentSlot};
use dotaoss_testkit::{
    ARENA_WEST, DurationExt, Interval, Seat, TestServer, arena_east, arena_offset, offset,
};

use super::{drow_passive_vs_sven, fx};

#[test]
fn gust_rank_sweep_mana_cd_silence_duration_and_inverse_distance_knockback() {
    // Ranks 1..4 (Dota 7.42a build 7029):
    // Mana = 55, CD = 18 / 16 / 14 / 12s, cast_point = 0.25s, range = 900, width = 250, speed = 2000.
    // silence_duration = 3 / 4 / 5 / 6s, knockback_distance_max = 450 (inversely proportional to distance).
    for (rank, cd_s, sil_s) in [(1u8, 18u64, 3u64), (2, 16, 4), (3, 14, 5), (4, 12, 6)] {
        let (mut s, [drow, close_sven, far_pudge]) = TestServer::arena([
            Seat::rad(HeroId::DROW_RANGER)
                .level(7)
                .learn(Ab::GUST, rank),
            Seat::dire(HeroId::SVEN).east(150),
            Seat::dire(HeroId::PUDGE).east(750),
        ])
        .passive()
        .build();
        s.hero(drow).set_vitals(None, Some(200));
        s.advance(100.ms());

        s.hero(drow).cast_on(Ab::GUST, arena_east(600)).until_cast();
        s.observe(drow)
            .mana
            .assert_in(Interval::data("Gust 55 mana cost + regen", 144..=147));
        s.observe(drow)
            .ability(Ab::GUST)
            .cooldown
            .assert_in(Interval::data(
                "Gust CD right after cast",
                Duration::from_secs(cd_s - 1)..=Duration::from_secs(cd_s),
            ));

        // Wait for wave + knockback (~1.2s): both silenced; close enemy knocked far east (~east(525)),
        // far enemy knocked much less (~east(825))!
        s.advance(1.2.s());
        s.observe(close_sven).silenced.assert_true();
        s.observe(far_pudge).silenced.assert_true();
        s.observe(close_sven)
            .pos
            .assert_outside(arena_east(150), fx(260));
        s.observe(far_pudge)
            .pos
            .assert_outside(arena_east(750), fx(30));
        s.observe(far_pudge).pos.assert_within(
            arena_east(750),
            Interval::data("Far enemy small knockback", fx(0)..=fx(200)),
        );

        // Silence timeline: still silenced 0.5s before end, cleared 0.5s after end!
        s.advance(Duration::from_secs(sil_s) - 1.6.s());
        s.observe(close_sven).silenced.assert_true();
        s.advance(1.1.s());
        s.observe(close_sven).silenced.assert_false();
    }
}

#[test]
fn gust_l20r_self_ms_bkb_basic_dispel_status_resist_reveal_invis_and_gleipnir_width() {
    // 1. L20R TalentSlot::of::<5>() (+50% self MS for silence_duration = 6s at R4 -> 310 * 1.5 = 465 MS),
    //    BKB blocks Gust silence & knockback, Basic Dispel clears silence, SnY (16% SR) shortens 6s -> 5.04s!
    let (mut s, [drow, sven, bkb_pudge]) = TestServer::arena([
        Seat::rad(HeroId::DROW_RANGER).level(20).learn(Ab::GUST, 4),
        Seat::dire(HeroId::SVEN)
            .east(300)
            .item("item_sange_and_yasha"),
        Seat::dire(HeroId::PUDGE)
            .east(450)
            .item("item_black_king_bar"),
    ])
    .passive()
    .build();
    s.hero(drow).talent(TalentSlot::of::<5>());
    s.hero(bkb_pudge)
        .use_item("item_black_king_bar")
        .until_cast();
    s.advance(100.ms());

    s.hero(drow).cast_on(Ab::GUST, arena_east(600)).until_cast();
    s.advance(0.4.s());
    s.observe(drow).has_effect(Ef::GUST_SELF_BUFF).assert_true();
    s.observe(drow).move_speed.assert_in(Interval::data(
        "L20R Gust +50% self MS (465)",
        fx(462)..=fx(468),
    ));
    // BKB'd Pudge stays at east(450) and is NOT silenced!
    s.observe(bkb_pudge).silenced.assert_false();
    s.observe(bkb_pudge).pos.assert_eq(arena_east(450));
    // SnY Sven silenced for 5.04s: active at 4.6s, gone by 5.5s!
    s.observe(sven).silenced.assert_true();
    s.advance(4.2.s()); // 4.6s after cast
    s.observe(sven).silenced.assert_true();
    s.advance(0.9.s()); // 5.5s > 5.04s
    s.observe(sven).silenced.assert_false();
    // Drow's L20R self MS lasts full 6.0s -> still active at 5.5s, expires by 6.4s!
    s.observe(drow).has_effect(Ef::GUST_SELF_BUFF).assert_true();
    s.advance(0.9.s());
    s.observe(drow)
        .has_effect(Ef::GUST_SELF_BUFF)
        .assert_false();
    s.observe(drow).move_speed.assert_eq(fx(310));

    // Basic dispel removes Gust silence immediately!
    s.hero(drow)
        .refresh_hero(true, true)
        .cast_on(Ab::GUST, arena_east(600))
        .until_cast();
    s.advance(0.5.s());
    s.observe(sven).silenced.assert_true();
    s.hero(sven).dispel(false, false);
    s.advance(100.ms());
    s.observe(sven).silenced.assert_false();

    // 2. Gust reveals invisible enemies (`gust_reveals_invis = 1`): Drow can attack invisible Nyx after Gust!
    let (mut s2, [drow2, nyx]) = TestServer::arena([
        Seat::rad(HeroId::DROW_RANGER)
            .level(7)
            .learn(Ab::GUST, 4)
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::NYX_ASSASSIN)
            .east(350)
            .level(6)
            .learn(Ab::VENDETTA, 1)
            .item(ItemId::HEART)
            .held()
            .no_auto_attack(),
    ])
    .build();
    s2.hero(nyx).cast(Ab::VENDETTA).until_cast();
    s2.advance(200.ms());
    s2.observe(nyx).invisible.assert_true();
    s2.hero(drow2)
        .cast_on(Ab::GUST, arena_east(500))
        .until_cast();
    s2.advance(0.6.s());
    s2.observe(nyx).silenced.assert_true();
    let m_rev = s2.checkpoint();
    s2.hero(drow2).attack(nyx).until_hit_on(nyx);
    s2.hero(drow2).hold();
    s2.observe_damage_since(m_rev, nyx)
        .by_attack()
        .assert_in(Interval::data(
            "Drow attacks Gust-revealed invisible Nyx",
            40..=120,
        ));

    // 3. Gleipnir (+60 AoE) widens `wave_width` (250 -> 310): enemy at y = -295 (south of arena is flat/open)
    //    is missed without Gleipnir, hit WITH Gleipnir!
    let (mut s3, [drow3, lateral]) = TestServer::arena([
        Seat::rad(HeroId::DROW_RANGER).level(7).learn(Ab::GUST, 4),
        Seat::dire(HeroId::SVEN).at(offset(ARENA_WEST, 400, -295)),
    ])
    .passive()
    .build();
    s3.hero(drow3)
        .cast_on(Ab::GUST, arena_east(600))
        .until_cast();
    s3.advance(0.6.s());
    s3.observe(lateral).silenced.assert_false();

    s3.hero(drow3)
        .item("item_gungir")
        .refresh_hero(true, true)
        .cast_on(Ab::GUST, arena_east(600))
        .until_cast();
    s3.advance(0.6.s());
    s3.observe(lateral).silenced.assert_true();
    let _ = (drow_passive_vs_sven, ItemId::HEART);
}

#[test]
fn drow_does_not_resume_her_attack_order_after_gust() {
    use dotaoss_proto::AbilityId as Ab;
    use dotaoss_proto::HeroId;
    use dotaoss_testkit::DurationExt;
    use dotaoss_testkit::Seat;
    use dotaoss_testkit::TestServer;
    use dotaoss_testkit::arena_east;

    let (mut s, [drow, sven]) = TestServer::arena([
        Seat::rad(HeroId::DROW_RANGER)
            .level(4)
            .learn(Ab::GUST, 1)
            .facing(arena_east(500))
            .passive(),
        Seat::dire(HeroId::SVEN).east(500).passive(),
    ])
    .build();
    s.hero(drow).attack(sven).until_damage_on(sven);
    s.hero(drow).cast_on(Ab::GUST, arena_east(500)).until_cast();
    let gust = s.checkpoint();
    s.advance(3.s());
    s.observe_damage_since(gust, sven).by_attack().assert_eq(0);
}

#[test]
#[ignore = "pv3 RED: Gust interpolates the time of its push between 0.4 and 0.9 s, 0.68 s at 400 units, where live Dota 7029 pushes at 500 units a second (250 units in 0.5 s): 0.6 s after the cast live has Lina at rest at east(650), dotaoss still at east(611)"]
fn gust_push_of_a_target_400_away_is_over_in_half_a_second() {
    // KV: `knockback_distance_max` 450, `knockback_duration` 0.9 at R4. The push covers
    // 450 * (1 - 400/900) = 250 units, and takes the same share of 0.9 s: 500 units a second.
    let (mut s, [drow, lina]) = TestServer::arena([
        Seat::rad(HeroId::DROW_RANGER).level(12).learn(Ab::GUST, 4),
        Seat::dire(HeroId::LINA).east(400),
    ])
    .passive()
    .facing_each_other()
    .build();
    s.advance(100.ms());
    s.hero(drow).cast_on(Ab::GUST, arena_east(800)).until_cast();
    s.advance(1.5.s());
    // Controls: where the push ends, and the silence it brings.
    s.observe(lina).silenced.assert_true();
    s.observe(lina).pos.assert_within(
        arena_east(650),
        Interval::data(
            "450 * (1 - 400/900) = 250 units, whole frames",
            fx(0)..=fx(1),
        ),
    );

    s.hero(lina).at(arena_east(400));
    s.hero(drow).refresh_hero(true, true);
    s.advance(100.ms());
    s.hero(drow).cast_on(Ab::GUST, arena_east(800)).until_cast();
    s.advance(0.6.s());
    s.observe(lina).pos.assert_within(
        arena_east(650),
        Interval::data("250 units in 0.5 s, whole frames", fx(0)..=fx(1)),
    );
}

#[test]
#[ignore = "pv3 RED: a push over the ground ends where it is aimed and not when its time is up, and its target walks against it all along: 1.5 s after Gust live Dota 7029 has a Lina who walks against it back at (390, 45), dotaoss still at (520, 101)"]
fn gust_push_holds_a_walking_target_and_lets_go_on_time() {
    let (mut s, [drow, lina, walker]) = TestServer::arena([
        Seat::rad(HeroId::DROW_RANGER).level(12).learn(Ab::GUST, 4),
        Seat::dire(HeroId::LINA).east(400),
        Seat::dire(HeroId::LINA)
            .offset(400, 100)
            .facing(arena_offset(0, 100)),
    ])
    .passive()
    .facing_each_other()
    .build();
    s.advance(100.ms());
    s.hero(drow).cast_on(Ab::GUST, arena_east(800)).until_cast();
    s.hero(walker).move_to(arena_offset(-1500, 100));
    s.advance(1.5.s());
    // Control: the one who stands ends where the push is aimed.
    s.observe(lina).pos.assert_within(
        arena_east(650),
        Interval::data(
            "450 * (1 - 400/900) = 250 units, whole frames",
            fx(0)..=fx(1),
        ),
    );
    // The same 250 units, then 0.8 s of her walk of 290 units a second.
    s.observe(walker).pos.assert_within(
        arena_offset(390, 45),
        Interval::data("live (390.3, 44.8), two frames of her walk", fx(0)..=fx(20)),
    );
}

#[test]
#[ignore = "pv3 RED: the push of Gust breaks a teleport, which in live Dota 7029 goes through: 3 s after it began Lina is home live, in dotaoss still at east(649)"]
fn gust_push_does_not_break_a_teleport() {
    let (mut s, [drow, lina]) = TestServer::arena([
        Seat::rad(HeroId::DROW_RANGER).level(12).learn(Ab::GUST, 4),
        Seat::dire(HeroId::LINA).east(400).item("item_tpscroll"),
    ])
    .passive()
    .facing_each_other()
    .build();
    s.advance(100.ms());
    let fountain = s.fountain_pos(lina.team());
    s.hero(lina)
        .refresh_hero(true, true)
        .use_item_on("item_tpscroll", fountain);
    s.advance(300.ms());
    s.hero(drow).cast_on(Ab::GUST, arena_east(800)).until_cast();
    s.advance(1.s());
    // Control: the wave caught her.
    s.observe(lina).silenced.assert_true();
    s.observe(lina).pos.assert_within(
        arena_east(650),
        Interval::data("the end of the push", fx(0)..=fx(2)),
    );
    s.advance(3.s());
    s.observe(lina)
        .pos
        .assert_outside(arena_east(650), fx(5000));
}
