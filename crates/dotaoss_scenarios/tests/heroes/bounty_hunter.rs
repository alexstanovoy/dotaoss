//! End-to-end causal tests for Bounty Hunter.

use dotaoss_proto::{
    AbilityId as Ab, EffectId as Ef, EventKind, HeroId, Inflictor, ItemId, StatusFlags, TalentSlot,
    Team, UnitKind, Vec2,
};
use dotaoss_testkit::{ARENA_WEST, DurationExt, Seat, SeatHandle, TestServer, arena_east, offset};

use dotaoss_scenarios::helpers::{ab_dmg, duel, fx, land_attack, pvs_pudge, vs_pudge};

fn bh(dx: i32, lvl: u8, skills: &[(Ab, u8)]) -> (TestServer, [SeatHandle; 2]) {
    vs_pudge(HeroId::BOUNTY_HUNTER, dx, lvl, skills)
}

fn is_tracked(s: &TestServer, b: SeatHandle, foe: SeatHandle) -> bool {
    s.view_of(b)
        .seat_hero(foe)
        .is_some_and(|u| u.has_effect(Ef::BOUNTY_HUNTER_TRACK))
}

#[test]
fn bounty_hunter_l1_stats_match_replay_and_generic_l10_damage_talent() {
    let (mut s, [b, _]) = bh(400, 1, &[]);
    let v = s.view(b);
    assert_eq!(
        (v.move_speed, v.max_mana, v.attack_damage_min),
        (fx(325), 315, 54)
    );
    s.hero(b).level(10);
    let dmg0 = s.view(b).attack_damage;
    s.hero(b).talent(TalentSlot(0));
    assert_eq!(s.view(b).attack_damage, dmg0 + 30);
}

#[test]
fn shuriken_toss_damage_slow_bounce_to_tracked_linkens_and_scepter() {
    let (mut s, [b, foe]) = bh(
        700,
        18,
        &[(Ab::SHURIKEN_TOSS, 4), (Ab::JINADA, 4), (Ab::TRACK, 3)],
    );
    let creep = s.spawn_demo_melee_creep(b, Team::Dire, arena_east(300));
    s.unit(creep).hold();
    s.hero(b).cast_on(Ab::TRACK, foe).until_cast();
    assert!(is_tracked(&s, b, foe));

    let m = s.checkpoint();
    s.hero(b)
        .cast_on(Ab::SHURIKEN_TOSS, creep)
        .until_hit_on(foe);
    assert!(ab_dmg(&s, b, m, creep, Ab::SHURIKEN_TOSS) > 0);
    assert!(ab_dmg(&s, b, m, foe, Ab::SHURIKEN_TOSS) > 0);

    // Linken's Sphere blocks primary Shuriken Toss.
    s.hero(foe).at(arena_east(350)).item(ItemId::LINKENS_SPHERE);
    s.hero(b).refresh_hero(true, true);
    let ml = s.checkpoint();
    s.hero(b).cast_on(Ab::SHURIKEN_TOSS, foe).until_cast();
    s.advance(0.8.s());
    assert_eq!(ab_dmg(&s, b, ml, foe, Ab::SHURIKEN_TOSS), 0);

    // Scepter: CD stays 5s + applies Jinada damage and gold steal on Shuriken Toss.
    s.hero(b).scepter().refresh_hero(true, true);
    s.hero(foe).add_gold(500);
    let (bg0, fg0) = (s.player(b).gold(), s.player(foe).gold());
    s.hero(b).cast_on(Ab::SHURIKEN_TOSS, foe).until_cast();
    let cd = s.view(b).ability_cooldown_remaining(Ab::SHURIKEN_TOSS);
    assert!(cd > 4.5.s() && cd <= 5.s());
    s.wait_until(1.5.s(), "Scepter Shuriken steals gold", |s| {
        s.player(b).gold() > bg0 && s.player(foe).gold() < fg0
    });
}

#[test]
fn jinada_autocast_gold_steal_break_and_l25_no_cooldown() {
    let (mut s, [b, foe, _]) = TestServer::arena([
        Seat::rad(HeroId::BOUNTY_HUNTER)
            .level(25)
            .learn(Ab::JINADA, 4)
            .held(),
        Seat::dire(HeroId::PUDGE)
            .east(120)
            .gold(500)
            .item(ItemId::HEART)
            .held(),
        Seat::dire(HeroId::SVEN).east(900),
    ])
    .build();
    let (bg0, fg0) = (s.player(b).gold(), s.player(foe).gold());
    s.hero(b).attack(foe);
    s.wait_until(2.s(), "Jinada procs", |s| {
        !s.view(b).ability_ready(Ab::JINADA)
    });
    s.hero(b).hold();
    assert_eq!(
        (s.player(b).gold() - bg0, fg0 - s.player(foe).gold()),
        (36, 36)
    );

    // L25L -> 0s Jinada CD; L20L -> +50 gold steal (36 -> 86).
    s.hero(b)
        .talent(TalentSlot(6))
        .talent(TalentSlot(4))
        .refresh_hero(true, true);
    let bg1 = s.player(b).gold();
    land_attack(&mut s, b, foe);
    assert_eq!(s.player(b).gold() - bg1, 86);
    assert!(s.view(b).ability_ready(Ab::JINADA));

    // Break suppresses Jinada gold steal.
    s.break_passives(b, 4.s());
    let bg2 = s.player(b).gold();
    land_attack(&mut s, b, foe);
    assert_eq!(s.player(b).gold(), bg2);
}

#[test]
fn shadow_walk_fade_invis_stun_and_shard_friendly_shadow() {
    let (mut s, [b, foe, ally]) = TestServer::arena([
        Seat::rad(HeroId::BOUNTY_HUNTER)
            .level(15)
            .learn(Ab::SHADOW_WALK, 4)
            .talent(TalentSlot(3))
            .held(),
        Seat::dire(HeroId::PUDGE).east(400).held(),
        Seat::rad(HeroId::SVEN).east(-200).held(),
    ])
    .build();
    let ms0 = s.view(b).move_speed;
    s.hero(b).cast(Ab::SHADOW_WALK).until_cast();
    s.expect_effect(b, Ef::BOUNTY_HUNTER_WIND_WALK);
    s.wait_until(1.s(), "Shadow Walk fades", |s| s.view(b).is_invisible());
    assert!(s.view(b).is_phased());
    assert_eq!(s.view(b).move_speed, ms0.mul_ratio(118, 100));

    s.hero(foe).at(arena_east(100));
    s.hero(b).attack(foe);
    s.wait_effect_end(b, Ef::BOUNTY_HUNTER_WIND_WALK);
    assert!(s.view(foe).is_stunned());

    // Shard: -5s Shadow Walk CD (10s) and Friendly Shadow (ally only).
    s.hero(b)
        .shard()
        .refresh_hero(true, true)
        .cast(Ab::SHADOW_WALK)
        .until_cast();
    let cd = s.view(b).ability_cooldown_remaining(Ab::SHADOW_WALK);
    assert!(cd > 9.5.s() && cd <= 10.s());
    s.hero(b)
        .try_cast_on(Ab::FRIENDLY_SHADOW, foe)
        .expect_any_rejected();
    s.expect_no_effect(foe, Ef::BOUNTY_HUNTER_WIND_WALK);

    s.hero(b).cast_on(Ab::FRIENDLY_SHADOW, ally).until_cast();
    s.wait_until(1.s(), "ally invisible", |s| {
        s.view(ally).has_effect(Ef::BOUNTY_HUNTER_WIND_WALK) && s.view(ally).is_invisible()
    });
}

#[test]
fn friendly_shadow_cooldown_scales_with_shadow_walk_rank() {
    let (mut s, [b, _, ally]) = TestServer::arena([
        Seat::rad(HeroId::BOUNTY_HUNTER).level(12).shard().held(),
        Seat::dire(HeroId::PUDGE).east(650),
        Seat::rad(HeroId::SVEN).east(200).held(),
    ])
    .build();
    for (rank, exp) in [(1, 13.0), (2, 12.0), (3, 11.0), (4, 10.0)] {
        s.hero(b)
            .learn(Ab::SHADOW_WALK, 1)
            .refresh_hero(true, true)
            .cast_on(Ab::FRIENDLY_SHADOW, ally)
            .until_cast();
        s.expect_effect(ally, Ef::BOUNTY_HUNTER_WIND_WALK);
        let cd = s.view(b).ability_cooldown_remaining(Ab::FRIENDLY_SHADOW);
        assert_eq!(cd, exp.s(), "rank {rank}");
    }
}

#[test]
fn track_pierces_bkb_true_sight_amp_and_kill_gold_plus_big_game_hunter() {
    let (mut s, [b, foe]) = pvs_pudge(
        HeroId::BOUNTY_HUNTER,
        400,
        18,
        &[(Ab::SHURIKEN_TOSS, 4), (Ab::TRACK, 3)],
    );
    s.hero(b).talent(TalentSlot(2));
    s.hero(foe).item(ItemId::SHADOW_BLADE);
    s.activate_bkb(foe);
    s.hero(foe).disarm_self(30.s()).hold();

    s.hero(b).cast_on(Ab::TRACK, foe).until_cast();
    assert!(is_tracked(&s, b, foe));
    s.all_vision(false);
    s.hero(foe)
        .use_item(ItemId::SHADOW_BLADE)
        .until_completed()
        .hold();
    s.wait_effect(foe, Ef::SHADOW_BLADE_INVIS);
    s.advance(500.ms());
    // Track ends the invisibility of whoever it marks, as Dota 7.42a reports it on its own view
    // (heroes::bounty_hunter::dotaoss_bug_track_clears_invisible_status_during_windwalk).
    assert!(!s.view(foe).is_invisible());
    assert!(s.view_of(b).seat_hero(foe).is_some());

    s.hero(foe).set_pools(1, 100);
    let g0 = s.player(b).gold();
    s.hero(b).cast_on(Ab::SHURIKEN_TOSS, foe).until_cast();
    s.wait_death(foe);
    assert!(s.player(b).gold() - g0 > 500);
}

#[test]
fn track_pays_unreliable_gold() {
    let payout = |track: bool| {
        let (mut s, [b, foe, ally, _, _, _]) = TestServer::arena([
            Seat::rad(HeroId::BOUNTY_HUNTER)
                .level(18)
                .skills(&[(Ab::SHURIKEN_TOSS, 4), (Ab::TRACK, 3)]),
            Seat::dire(HeroId::PUDGE).east(400),
            Seat::rad(HeroId::LION).offset(400, 100),
            Seat::dire(HeroId::SVEN).east(2000).gold(5000),
            Seat::dire(HeroId::SVEN).east(2100).gold(5000),
            Seat::dire(HeroId::SVEN).east(2200).gold(5000),
        ])
        .passive()
        .build();
        if track {
            s.hero(b).cast_on(Ab::TRACK, foe).until_cast();
            assert!(is_tracked(&s, b, foe));
        }
        let r0 = [
            s.player(b).reliable_gold.unwrap(),
            s.player(ally).reliable_gold.unwrap(),
        ];
        let u0 = [
            s.player(b).unreliable_gold().unwrap(),
            s.player(ally).unreliable_gold().unwrap(),
        ];
        s.hero(foe).set_pools(1, 100);
        s.hero(b).cast_on(Ab::SHURIKEN_TOSS, foe).until_cast();
        s.wait_death(foe);
        (
            [
                s.player(b).reliable_gold.unwrap() - r0[0],
                s.player(ally).reliable_gold.unwrap() - r0[1],
            ],
            [
                s.player(b).unreliable_gold().unwrap() - u0[0],
                s.player(ally).unreliable_gold().unwrap() - u0[1],
            ],
        )
    };
    let ((rp, up), (rt, ut)) = (payout(false), payout(true));
    assert_eq!(rt, rp);
    assert_eq!([ut[0] - up[0], ut[1] - up[1]], [240, 120]);
}

#[test]
fn shuriken_range_scaling_track_preserves_invis_and_big_game_hunter_top3() {
    let (mut s, [b, foe, ally]) = TestServer::arena([
        Seat::rad(HeroId::BOUNTY_HUNTER)
            .level(18)
            .skills(&[(Ab::SHURIKEN_TOSS, 1), (Ab::SHADOW_WALK, 4), (Ab::TRACK, 3)])
            .shard()
            .passive(),
        Seat::dire(HeroId::PUDGE)
            .east(450)
            .item(ItemId::HEART)
            .passive(),
        Seat::rad(HeroId::SVEN).east(-200),
    ])
    .build();
    assert_eq!(s.view(b).ability(Ab::SHURIKEN_TOSS).range, Some(375));
    s.hero(b).cast_on(Ab::SHURIKEN_TOSS, foe).until_cast();
    assert!(s.view(b).pos.x > ARENA_WEST.x);

    // L4 (525u): casts from 440u without moving, walks from 570u; Scepter (600u): casts from 570u.
    s.hero(b)
        .hold()
        .learn(Ab::SHURIKEN_TOSS, 3)
        .refresh_hero(true, true)
        .at(ARENA_WEST)
        .hold();
    let p1 = s.view(b).pos;
    s.hero(b).cast_on(Ab::SHURIKEN_TOSS, foe).until_cast();
    assert_eq!(s.view(b).pos, p1);

    s.hero(foe).at(arena_east(580)).hold();
    s.hero(b)
        .hold()
        .refresh_hero(true, true)
        .at(ARENA_WEST)
        .hold();
    let p2 = s.view(b).pos;
    s.hero(b).cast_on(Ab::SHURIKEN_TOSS, foe).until_cast();
    assert!(s.view(b).pos.x > p2.x);

    s.hero(b)
        .hold()
        .scepter()
        .refresh_hero(true, true)
        .at(ARENA_WEST)
        .hold();
    let p3 = s.view(b).pos;
    s.hero(b).cast_on(Ab::SHURIKEN_TOSS, foe).until_cast();
    assert_eq!(s.view(b).pos, p3);
    s.hero(foe).at(arena_east(450)).hold();

    // Track and Friendly Shadow preserve Shadow Walk invisibility.
    s.hero(b).cast(Ab::SHADOW_WALK).until_cast();
    s.wait_until(1.s(), "Shadow Walk fades", |s| s.view(b).is_invisible());
    s.hero(b).cast_on(Ab::TRACK, foe).until_cast();
    assert!(is_tracked(&s, b, foe) && s.view(b).is_invisible());
    s.hero(b).cast_on(Ab::FRIENDLY_SHADOW, ally).until_cast();
    assert!(s.view(b).is_invisible());

    // Big Game Hunter boosts top-3 net worth kill gold vs #4.
    let kill_gold = |top3: bool| {
        let (mut st, [b, f, d1, d2, d3]) = TestServer::arena([
            Seat::rad(HeroId::BOUNTY_HUNTER)
                .level(18)
                .learn(Ab::SHURIKEN_TOSS, 4)
                .held(),
            Seat::dire(HeroId::PUDGE).east(350).hp(10),
            Seat::dire(HeroId::SVEN).east(2000),
            Seat::dire(HeroId::SVEN).east(2100),
            Seat::dire(HeroId::SVEN).east(2200),
        ])
        .build();
        if top3 {
            st.hero(f).add_gold(5000);
        } else {
            for r in [d1, d2, d3] {
                st.hero(r).add_gold(5000);
            }
        }
        let g0 = st.player(b).gold();
        st.hero(b).cast_on(Ab::SHURIKEN_TOSS, f).until_cast();
        st.wait_death(f);
        st.player(b).gold() - g0
    };
    assert!(kill_gold(true) > kill_gold(false));
}

#[test]
fn manual_jinada_waits_for_the_previous_attack_cycle() {
    let (mut s, [b, foe]) = bh(120, 1, &[]);
    s.hero(foe).add_gold(500);
    s.hero(b).attack(foe).until_hit_on(foe);
    let g0 = s.player(b).gold();
    s.hero(b).learn(Ab::JINADA, 1);
    s.hero(b).try_cast_on(Ab::JINADA, foe).allow_rejected();
    s.advance(150.ms());
    assert_eq!(s.player(b).gold(), g0);
    assert!(s.view(b).ability_ready(Ab::JINADA));
}

#[test]
fn jinada_procs_only_while_its_autocast_is_on_and_a_silence_does_not_stop_it() {
    let stolen = |auto: bool, silenced: bool| {
        let (mut s, [b, foe]) = bh(120, 25, &[(Ab::JINADA, 4)]);
        s.hero(foe).add_gold(500);
        if !auto {
            s.hero(b).toggle_auto(Ab::JINADA);
        }
        if silenced {
            s.hero(foe)
                .item("item_orchid")
                .use_item_on("item_orchid", b);
            s.wait_status(b, StatusFlags::SILENCED);
        }
        let g0 = s.player(b).gold();
        land_attack(&mut s, b, foe);
        s.player(b).gold() - g0
    };
    assert_eq!(
        (
            stolen(true, false),
            stolen(false, false),
            stolen(true, true)
        ),
        (36, 0, 36)
    );
}

#[test]
fn a_lotus_orb_sends_a_shuriken_back_as_the_original_strikes() {
    let (mut s, [b, foe]) = bh(400, 10, &[(Ab::SHURIKEN_TOSS, 4)]);
    s.activate_lotus(foe);
    s.hero(foe).hold();
    let m = s.checkpoint();
    s.hero(b).cast_on(Ab::SHURIKEN_TOSS, foe).until_cast();
    s.wait_until(3.s(), "both Shurikens strike", |s| {
        ab_dmg(s, b, m, foe, Ab::SHURIKEN_TOSS) > 0 && ab_dmg(s, b, m, b, Ab::SHURIKEN_TOSS) > 0
    });
}

#[test]
fn bounty_hunter_shuriken_toss_projected_as_in_flight_missile() {
    let (mut s, [b, axe]) = duel(
        HeroId::BOUNTY_HUNTER,
        HeroId::AXE,
        340,
        1,
        &[(Ab::SHURIKEN_TOSS, 1)],
    );
    let m = s.checkpoint();
    s.hero(b).cast_on(Ab::SHURIKEN_TOSS, axe);
    let saw = s.observe_until(
        "Shuriken flies and damages Axe",
        |s| {
            s.view_of(b)
                .projectiles
                .iter()
                .any(|p| p.inflictor == Some(Inflictor::Ability(Ab::SHURIKEN_TOSS)))
        },
        |s| ab_dmg(s, b, m, axe, Ab::SHURIKEN_TOSS) > 0,
    );
    assert!(saw);
}

#[test]
fn bounty_hunter_track_debuff_is_hidden_from_enemies() {
    let (mut s, [b, axe]) = duel(
        HeroId::BOUNTY_HUNTER,
        HeroId::AXE,
        350,
        6,
        &[(Ab::TRACK, 1)],
    );
    s.hero(axe).root_self(10.s()).disarm_self(10.s());
    s.hero(b).cast_on(Ab::TRACK, axe).until_cast();
    let aid = s.entity_of(b, axe).unwrap();
    s.wait_until(1.s(), "Radiant sees Track", |s| {
        s.view_of(b)
            .unit(aid)
            .is_some_and(|u| u.has_effect(Ef::BOUNTY_HUNTER_TRACK))
    });
    s.expect_no_effect(axe, Ef::BOUNTY_HUNTER_TRACK);
}

#[test]
fn bounty_hunter_track_pays_bonus_gold_when_tracked_enemy_is_denied() {
    const MID: Vec2 = Vec2::from_ints(8400, 8400);
    let (mut s, [b, qop, axe, sven]) = TestServer::arena([
        Seat::rad(HeroId::BOUNTY_HUNTER)
            .at(MID)
            .level(6)
            .learn(Ab::TRACK, 1),
        Seat::rad(HeroId::QUEEN_OF_PAIN)
            .at(offset(MID, 0, 250))
            .learn(Ab::SHADOW_STRIKE, 1),
        Seat::dire(HeroId::AXE).at(offset(MID, 350, 0)),
        Seat::dire(HeroId::SVEN).at(offset(MID, 430, 0)),
    ])
    .build();
    s.hero(axe).root_self(15.s()).disarm_self(15.s());
    s.hero(sven).root_self(15.s());
    s.hero(b).cast_on(Ab::TRACK, axe).until_cast();
    s.hero(qop)
        .cast_on(Ab::SHADOW_STRIKE, axe)
        .until_effect(axe, Ef::QOP_SHADOW_STRIKE);

    s.hero(b).at(offset(MID, -400, 0));
    s.hero(qop).at(offset(MID, -400, 250));
    s.hero(sven).item(ItemId::RAPIER);
    s.hero(axe).set_pools(15, 100);
    let (g0, m) = (s.player(b).gold(), s.checkpoint());
    s.hero(sven).attack(axe);
    s.wait_until(2.s(), "Sven denies Axe", |s| {
        s.events_for(sven)
            .since(m)
            .all()
            .any(|e| matches!(e.kind, EventKind::Died { denied: true, .. }))
    });
    let exp = dotaoss_core::heroes::bounty_hunter::data::BOUNTY_HUNTER_TRACK_V
        .bonus_gold_self
        .first()
        .int();
    assert!(s.player(b).gold() - g0 >= exp);
}

#[test]
fn bounty_hunter_shuriken_toss_is_disjointable_by_blink() {
    let (mut s, [b, axe]) = TestServer::arena([
        Seat::rad(HeroId::BOUNTY_HUNTER).learn(Ab::SHURIKEN_TOSS, 1),
        Seat::dire(HeroId::AXE)
            .east(360)
            .item(ItemId::BLINK_DAGGER)
            .passive(),
    ])
    .build();
    s.hero(b).cast_on(Ab::SHURIKEN_TOSS, axe).until_launched();
    let m = s.checkpoint();
    s.hero(axe)
        .use_item_on(ItemId::BLINK_DAGGER, arena_east(1060))
        .until_cast();
    s.wait_for_no_projectiles(b, 1.5.s());
    assert_eq!(s.ability_damage_since(axe, m, Ab::SHURIKEN_TOSS, axe), 0);
}

#[test]
fn bounty_hunter_track_can_target_spirit_bear() {
    let (mut s, [b, ld]) = duel(
        HeroId::BOUNTY_HUNTER,
        HeroId::LONE_DRUID,
        300,
        6,
        &[(Ab::TRACK, 1)],
    );
    s.hero(ld)
        .root_self(15.s())
        .disarm_self(15.s())
        .cast(Ab::SPIRIT_BEAR)
        .until_cast();
    let bear = s.wait_spawn(b, "Spirit Bear", |u| u.kind == UnitKind::CreepHero);
    s.hero(b).cast_on(Ab::TRACK, bear).until_cast();
    s.wait_until(1.s(), "Spirit Bear tracked", |s| {
        s.view_of(b)
            .unit(bear.id())
            .is_some_and(|u| u.has_effect(Ef::BOUNTY_HUNTER_TRACK))
    });
}

#[test]
fn shuriken_toss_equal_distance_bounce_breaks_ties_by_seed_not_slot() {
    const MID: Vec2 = Vec2::from_ints(8400, 8400);
    let (mut sven_n, mut viper_n) = (0usize, 0usize);
    for seed in 1u8..=20 {
        let (mut s, [b, axe, sven, viper]) = TestServer::arena([
            Seat::rad(HeroId::BOUNTY_HUNTER)
                .at(MID)
                .level(6)
                .skills(&[(Ab::SHURIKEN_TOSS, 1), (Ab::TRACK, 1)]),
            Seat::dire(HeroId::AXE).at(offset(MID, 200, 0)),
            Seat::dire(HeroId::SVEN).at(offset(MID, 200, 650)),
            Seat::dire(HeroId::VIPER).at(offset(MID, 200, -650)),
        ])
        .master_key([seed; 32])
        .wtf(true)
        .build();
        for seat in [axe, sven, viper] {
            s.hero(seat).root_self(15.s()).disarm_self(15.s());
        }
        s.hero(b)
            .cast_on(Ab::TRACK, sven)
            .until_cast()
            .cast_on(Ab::TRACK, viper)
            .until_cast();
        let (sid, vid) = (
            s.entity_of(b, sven).unwrap(),
            s.entity_of(b, viper).unwrap(),
        );
        let first = s
            .measure(b, |s| {
                s.hero(b).cast_on(Ab::SHURIKEN_TOSS, axe).until_cast();
                s.advance(1.5.s());
            })
            .all()
            .find_map(|e| match e.kind {
                EventKind::Damaged {
                    target,
                    inflictor: Some(Inflictor::Ability(Ab::SHURIKEN_TOSS)),
                    ..
                } if target == sid || target == vid => Some(target),
                _ => None,
            });
        if first == Some(sid) {
            sven_n += 1;
        } else {
            viper_n += 1;
        }
    }
    assert!(sven_n > 0 && viper_n > 0, "sven={sven_n}, viper={viper_n}");
}

#[test]
fn bh_scepter_shuriken_cd_stays_5s_and_ember_scepter_remnant_stays_150_mana() {
    let (mut s, [b, ember, axe]) = TestServer::arena([
        Seat::rad(HeroId::BOUNTY_HUNTER)
            .level(18)
            .max_abilities()
            .scepter(),
        Seat::rad(HeroId::EMBER_SPIRIT)
            .east(-180)
            .level(18)
            .max_abilities()
            .scepter(),
        Seat::dire(HeroId::AXE).east(250),
    ])
    .build();
    s.hero(b).cast_on(Ab::SHURIKEN_TOSS, axe).until_cast();
    assert_eq!(
        s.view(b).ability_cooldown_remaining(Ab::SHURIKEN_TOSS),
        5.s()
    );
    assert_eq!(
        s.view(ember).ability(Ab::ACTIVATE_FIRE_REMNANT).mana_cost,
        Some(150)
    );
}

/// Dota 7.42a exposes a tracked hero as visible while Silver Edge's windwalk is active.
/// `crates/dotaoss_server/src/game/project.rs:3601` reports raw concealment as invisibility even
/// when Track supplies True Sight. Bug class: client-visible status projection.
#[test]
fn dotaoss_bug_track_clears_invisible_status_during_windwalk() {
    use dotaoss_proto::AbilityId as Ab;
    use dotaoss_proto::EffectId as Ef;
    use dotaoss_proto::HeroId;
    use dotaoss_testkit::DurationExt;
    use dotaoss_testkit::Seat;
    use dotaoss_testkit::TestServer;

    let (mut s, [bounty, pudge]) = TestServer::arena([
        Seat::rad(HeroId::BOUNTY_HUNTER)
            .level(18)
            .learn(Ab::TRACK, 3)
            .passive(),
        Seat::dire(HeroId::PUDGE)
            .east(260)
            .item("item_silver_edge")
            .passive(),
    ])
    .build();
    s.hero(bounty).cast_on(Ab::TRACK, pudge).until_cast();
    s.hero(pudge).use_item("item_silver_edge").until_cast();
    s.advance(700.ms());
    s.observe(pudge)
        .has_effect(Ef::SILVER_EDGE_INVIS)
        .assert_true();
    s.observe(pudge).invisible.assert_false();
}

/// Friendly Shadow refuses to target Bounty Hunter himself in Dota 7.42a build 6997.
#[test]
fn dotaoss_bug_friendly_shadow_refuses_its_caster() {
    use dotaoss_proto::AbilityId as Ab;
    use dotaoss_proto::HeroId;
    use dotaoss_testkit::DurationExt;
    use dotaoss_testkit::Seat;
    use dotaoss_testkit::TestServer;

    let (mut s, [bounty]) = TestServer::arena([Seat::rad(HeroId::BOUNTY_HUNTER)
        .learn(Ab::SHADOW_WALK, 1)
        .shard()
        .mana(200)
        .passive()])
    .build();
    s.observe(bounty)
        .ability(Ab::FRIENDLY_SHADOW)
        .level
        .assert_eq(1);
    s.hero(bounty)
        .try_cast_on(Ab::FRIENDLY_SHADOW, bounty)
        .allow_rejected();
    s.advance(800.ms());
    s.observe(bounty).mana.assert_ge(200);
}

/// Friendly Shadow grants no invisibility in Dota 7.42a build 6997 while Shadow Walk is unlearned.
#[test]
fn dotaoss_bug_friendly_shadow_invisibility_requires_learned_shadow_walk() {
    use dotaoss_proto::AbilityId as Ab;
    use dotaoss_proto::HeroId;
    use dotaoss_testkit::DurationExt;
    use dotaoss_testkit::Seat;
    use dotaoss_testkit::TestServer;

    let (mut s, [bounty, axe]) = TestServer::arena([
        Seat::rad(HeroId::BOUNTY_HUNTER).shard().passive(),
        Seat::rad(HeroId::AXE).east(160).passive(),
    ])
    .build();
    s.observe(bounty)
        .ability(Ab::SHADOW_WALK)
        .level
        .assert_eq(0);
    s.hero(bounty)
        .cast_on(Ab::FRIENDLY_SHADOW, axe)
        .until_cast();
    s.advance(800.ms());
    s.observe(axe).invisible.assert_false();
}
