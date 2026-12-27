//! Section E: R — Wheel of Wonder (`ringmaster_wheel`).

use dotaoss_scenarios::Build as _;
use std::time::Duration;

use dotaoss_proto::{AbilityId as Ab, HeroId, ItemId, TalentSlot, Vec2};
use dotaoss_testkit::{DurationExt, Interval, Seat, TestServer, arena_east, arena_offset};

use super::fx;

#[test]
fn wheel_of_wonder_rank_sweep_mana_cd_sideways_knockback_mesmerize_phased_aura_explosion_and_bkb() {
    // Ranks 1..3 (Dota 7.42a build 7029):
    // Mana = 150 / 225 / 300, CD = 90 / 80 / 70s, cast_point = 0.2s, min_range = 700,
    // radius = 500 (+150 L25R TalentSlot::of::<7>() -> 650), aura DPS = 50 / 70 / 90 + -50% slow,
    // mesmerize after 0.5s facing (silenced + muted + disarmed + phased, NOT stunned),
    // explosion = 275 / 425 / 575 Magical!
    // (Note: Ef::RINGMASTER_WHEEL_MESMERIZE maps to wrong modifier name in dotaoss_core vs live 7029,
    // so assert mesmerize via its exact observable states: silenced, muted, disarmed, phased!)
    for (rank, mana_cost, cd_s, dmg) in
        [(1u8, 150, 90u64, 315), (2, 225, 80, 467), (3, 300, 70, 651)]
    {
        let (mut s, [rm, pudge]) = TestServer::arena([
            Seat::rad(HeroId::RINGMASTER)
                .level(18)
                .learn(Ab::WHEEL_OF_WONDER, rank),
            // Place Pudge at east(500) facing east(900) (toward Wheel landing at east(800))!
            Seat::dire(HeroId::PUDGE)
                .east(500)
                .facing(arena_east(900))
                .item(ItemId::HEART),
        ])
        .passive()
        .build();
        s.hero(rm).set_vitals(None, Some(400));
        s.advance(100.ms());

        let m = s.checkpoint();
        s.hero(rm)
            .cast_on(Ab::WHEEL_OF_WONDER, arena_east(800))
            .until_cast();
        s.observe(rm).mana.assert_in(Interval::data(
            "400 - mana_cost + 0.2s regen",
            (400 - mana_cost)..=(400 - mana_cost + 3),
        ));
        s.observe(rm)
            .ability(Ab::WHEEL_OF_WONDER)
            .cooldown
            .assert_in(Interval::data(
                "Wheel CD right after cast",
                Duration::from_secs(cd_s - 1)..=Duration::from_secs(cd_s),
            ));

        // Wheel rolls 800u at 1200u/s = 0.67s, then 0.5s face_duration -> mesmerized by 1.5s!
        s.advance(1.5.s());
        s.observe(pudge).silenced.assert_true();
        s.observe(pudge).muted.assert_true();
        s.observe(pudge).disarmed.assert_true();
        s.observe(pudge).phased.assert_true();

        // Wait past detonation (wheel_stun 2.5/2.75/3.0s): 6, 6 and 7 beats of the aura and the
        // explosion.
        s.advance(3.6.s());
        s.observe(pudge).silenced.assert_false();
        s.observe_damage_since(m, pudge)
            .by_ability(Ab::WHEEL_OF_WONDER)
            .assert_in(Interval::data("Wheel aura+explosion", dmg..=dmg + 2));
    }

    // Sideways knockback on roll-through (perpendicular +Y 100u, NOT forward along +X)!
    let (mut s2, [rm2, sven]) = TestServer::arena([
        Seat::rad(HeroId::RINGMASTER)
            .level(6)
            .learn(Ab::WHEEL_OF_WONDER, 1),
        Seat::dire(HeroId::SVEN)
            .at(Vec2::from_ints(13248 + 300, 5020))
            .item(ItemId::HEART),
    ])
    .passive()
    .build();
    s2.advance(100.ms());
    s2.hero(rm2)
        .cast_on(Ab::WHEEL_OF_WONDER, arena_east(800))
        .until_cast();
    s2.advance(700.ms());
    s2.observe(sven).pos.assert_within(
        Vec2::from_ints(13248 + 300, 5120),
        Interval::data("Wheel knocks Sven sideways (+Y 100u)", fx(0)..=fx(2)),
    );

    // BKB blocks Wheel slow & mesmerize, while L25R TalentSlot::of::<7>() (+150 radius -> 650u) reaches 580u away!
    let (mut s3, [rm3, p3, far_foe]) = TestServer::arena([
        Seat::rad(HeroId::RINGMASTER)
            .level(25)
            .learn(Ab::WHEEL_OF_WONDER, 3)
            .talent(TalentSlot::of::<7>()), // L25R +150 Wheel radius -> 650u
        Seat::dire(HeroId::PUDGE)
            .east(600)
            .facing(arena_east(900))
            .item(ItemId::HEART)
            .item("item_black_king_bar"),
        Seat::dire(HeroId::SVEN)
            .at(Vec2::from_ints(13248 + 800, 5000 + 580)) // 580u north of Wheel at east(800): >500 bare, <650 L25R!
            .facing(arena_east(800))
            .item(ItemId::HEART),
    ])
    .passive()
    .build();
    s3.hero(p3).use_item("item_black_king_bar").until_cast();
    let m3 = s3.checkpoint();
    s3.hero(rm3)
        .cast_on(Ab::WHEEL_OF_WONDER, arena_east(800))
        .until_cast();
    s3.advance(2.0.s());
    s3.observe(p3).silenced.assert_false();
    s3.observe(p3).move_speed.assert_eq(fx(280));
    s3.observe(far_foe)
        .move_speed
        .assert_ratio(325, 2, "L25R 650u Wheel slows 580u Sven by 50%");
    s3.observe_damage_since(m3, far_foe)
        .by_ability(Ab::WHEEL_OF_WONDER)
        .assert_in(Interval::data(
            "L25R 650u Wheel deals R3 aura dmg at 580u (2 ticks = ~66)",
            66..=66,
        ));
}

#[test]
fn wheel_of_wonder_full_aura_and_explosion_damage_matches_live_dota() {
    let (mut s, [rm, pudge]) = TestServer::arena([
        Seat::rad(HeroId::RINGMASTER)
            .level(18)
            .learn(Ab::WHEEL_OF_WONDER, 1),
        Seat::dire(HeroId::PUDGE)
            .east(500)
            .facing(arena_east(900))
            .item(ItemId::HEART),
    ])
    .passive()
    .build();
    s.advance(100.ms());

    let m = s.checkpoint();
    s.hero(rm)
        .cast_on(Ab::WHEEL_OF_WONDER, arena_east(800))
        .until_cast();
    // Control: mesmerize + 50% slow apply.
    s.advance(1.5.s());
    s.observe(pudge).silenced.assert_true();
    s.observe(pudge).move_speed.assert_eq(fx(140));

    // Full R1 Wheel aura + explosion deals 315 post-27% MR.
    s.advance(3.6.s());
    s.observe_damage_since(m, pudge)
        .by_ability(Ab::WHEEL_OF_WONDER)
        .assert_in(Interval::data(
            "R1 Wheel full aura+explosion = 315 (live 315 in 2 runs)",
            315..=315,
        ));
}

#[test]
#[ignore = "pv3 RED: whom the Wheel of Wonder draws in it draws to 24 units from itself, in live Dota 7029 no nearer than 175: from 350 units north of it Lina comes to rest 176 from it live and 21 in dotaoss"]
fn wheel_of_wonder_draws_its_victim_no_nearer_than_a_hundred_seventy_five_units() {
    let (mut s, [rm, lina]) = TestServer::arena([
        Seat::rad(HeroId::RINGMASTER)
            .level(12)
            .learn(Ab::WHEEL_OF_WONDER, 2)
            .passive(),
        // Not held: a held hero turns back to the east on live, and then does not look at it.
        Seat::dire(HeroId::LINA)
            .offset(700, 350)
            .facing(arena_east(700))
            .item(ItemId::HEART)
            .item(ItemId::HEART)
            .item(ItemId::HEART)
            .no_auto_attack(),
    ])
    .build();
    s.advance(100.ms());
    s.hero(rm)
        .cast_on(Ab::WHEEL_OF_WONDER, arena_east(700))
        .until_cast();
    s.advance(3.4.s());
    // Controls: still under its spell, and drawn in.
    s.observe(lina).silenced.assert_true();
    s.observe(lina)
        .pos
        .assert_outside(arena_offset(700, 350), fx(150));
    s.observe(lina).pos.assert_within(
        arena_offset(700, 176),
        Interval::data("175 units away, a frame of her walk", fx(0)..=fx(6)),
    );
}
