//! End-to-end causal tests for Bounty Hunter.

use bota_proto::{
    AbilityId as Ab, CreepTier, EffectId as Ef, Fixed, HeroId, Inflictor, ItemId, TalentSlot, Team,
    UnitKind,
};
use bota_testkit::{ARENA_WEST, SeatSpec, TestServer, east, ms, offset, secs};

#[test]
fn bounty_hunter_l1_stats_match_replay_and_generic_l10_damage_talent() {
    let (mut s, [bh, _foe]) = TestServer::arena_duel_at(HeroId::BOUNTY_HUNTER, HeroId::PUDGE, 400);
    let st = s.view(bh);
    assert_eq!(st.move_speed, Fixed::from_int(325));
    assert_eq!(st.max_mana, 315);
    assert_eq!(st.attack_damage_min, 54);

    s.hero(bh).level(10).talent(TalentSlot(0));
    // Verify L10L +30 damage talent adds exactly +30 on top of level-10 base damage.
    let (mut s2, [bh2, _]) = TestServer::arena_duel_at(HeroId::BOUNTY_HUNTER, HeroId::PUDGE, 400);
    s2.hero(bh2).level(10);
    let dmg_l10 = s2.view(bh2).attack_damage;
    s2.hero(bh2).talent(TalentSlot(0));
    assert_eq!(s2.view(bh2).attack_damage, dmg_l10 + 30);
}

#[test]
fn shuriken_toss_damage_slow_bounce_to_tracked_linkens_and_scepter() {
    let (mut s, [bh, foe]) = TestServer::arena_duel_at(HeroId::BOUNTY_HUNTER, HeroId::PUDGE, 700);
    s.hero(bh)
        .level(18)
        .learn(Ab::SHURIKEN_TOSS, 4)
        .learn(Ab::JINADA, 4)
        .learn(Ab::TRACK, 3)
        .hold();
    s.hero(foe).hold();

    let creep = s.spawn_demo_lane_creep(
        bh,
        Team::Dire,
        UnitKind::CreepMelee,
        CreepTier::Normal,
        east(ARENA_WEST, 300),
    );
    s.unit(creep).hold();

    s.hero(bh).cast_on(Ab::TRACK, foe).until_cast();
    assert!(
        s.view_of(bh)
            .seat_hero(foe)
            .expect("tracked foe visible")
            .has_effect(Ef::BOUNTY_HUNTER_TRACK)
    );

    // Cast Shuriken Toss on creep -> damages creep AND bounces to Tracked foe 400u beyond.
    let m1 = s.checkpoint();
    s.hero(bh).cast_on(Ab::SHURIKEN_TOSS, creep).until_cast();
    s.wait_until(secs(2.0), "Shuriken bounces to Tracked foe", |s| {
        s.events_for(bh)
            .since(m1)
            .damaged(foe)
            .by(Inflictor::Ability(Ab::SHURIKEN_TOSS))
            .total()
            > 0
    });
    assert!(
        s.events_for(bh)
            .since(m1)
            .damaged_unit(creep.id())
            .by(Inflictor::Ability(Ab::SHURIKEN_TOSS))
            .total()
            > 0
    );

    // Linken's Sphere blocks primary Shuriken Toss.
    s.hero(foe)
        .at(east(ARENA_WEST, 350))
        .item(ItemId::LINKENS_SPHERE);
    s.hero(bh).refresh_hero(true, true);
    let m2 = s.checkpoint();
    s.hero(bh).cast_on(Ab::SHURIKEN_TOSS, foe).until_cast();
    s.advance(secs(0.8));
    assert_eq!(
        s.events_for(bh)
            .since(m2)
            .damaged(foe)
            .by(Inflictor::Ability(Ab::SHURIKEN_TOSS))
            .total(),
        0,
        "Linken's blocks primary Shuriken Toss"
    );

    // Scepter (7.42a): cooldown stays 5s + applies Jinada damage and gold steal on Shuriken Toss.
    s.hero(bh).scepter().refresh_hero(true, true);
    s.hero(foe).add_gold(500);
    let (bh_g0, foe_g0) = (s.player(bh).gold(), s.player(foe).gold());
    s.hero(bh).cast_on(Ab::SHURIKEN_TOSS, foe).until_cast();
    let cd = s.ticks_to_dur(s.view(bh).ability(Ab::SHURIKEN_TOSS).cooldown_left);
    assert!(
        cd > secs(4.5) && cd <= secs(5.0),
        "Scepter Shuriken CD stays 5s, got {cd:?}"
    );
    s.wait_until(secs(1.5), "Scepter Shuriken steals gold", |s| {
        s.player(bh).gold() > bh_g0 && s.player(foe).gold() < foe_g0
    });
}

#[test]
fn jinada_autocast_gold_steal_break_and_l25_no_cooldown() {
    let (mut s, [bh, foe, _breaker]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::BOUNTY_HUNTER).at(ARENA_WEST),
            SeatSpec::dire(HeroId::PUDGE).at(east(ARENA_WEST, 120)),
            SeatSpec::dire(HeroId::SVEN).at(east(ARENA_WEST, 900)),
        ])
        .build();
    s.hero(bh).level(25).learn(Ab::JINADA, 4).hold();
    s.hero(foe).add_gold(500).item(ItemId::HEART).hold();

    let (bh_g0, foe_g0) = (s.player(bh).gold(), s.player(foe).gold());
    s.hero(bh).attack(foe);
    s.wait_until(secs(2.0), "Jinada procs on attack", |s| {
        !s.view(bh).ability_ready(Ab::JINADA)
    });
    s.hero(bh).hold();
    assert_eq!(s.player(bh).gold() - bh_g0, 36);
    assert_eq!(foe_g0 - s.player(foe).gold(), 36);

    // L25L (slot 6) -> 0s Jinada cooldown; L20L (slot 4) -> +50 gold steal (36 -> 86).
    s.hero(bh)
        .talent(TalentSlot(6))
        .talent(TalentSlot(4))
        .refresh_hero(true, true);
    let bh_g1 = s.player(bh).gold();
    let m1 = s.checkpoint();
    s.hero(bh).attack(foe);
    s.wait_until(secs(2.0), "L20+L25 Jinada hits", |s| {
        s.events_for(bh)
            .since(m1)
            .damaged(foe)
            .by_source_seat(bh)
            .by_attack()
            .total()
            > 0
    });
    s.hero(bh).hold();
    assert_eq!(s.player(bh).gold() - bh_g1, 86);
    assert!(
        s.view(bh).ability_ready(Ab::JINADA),
        "L25 sets Jinada CD to 0"
    );

    // Break suppresses Jinada gold steal.
    s.apply_silver_edge_break(bh);
    let bh_g2 = s.player(bh).gold();
    let m2 = s.checkpoint();
    s.hero(bh).attack(foe);
    s.wait_until(secs(2.0), "Broken BH attacks foe", |s| {
        s.events_for(bh)
            .since(m2)
            .damaged(foe)
            .by_source_seat(bh)
            .by_attack()
            .total()
            > 0
    });
    s.hero(bh).hold();
    assert_eq!(
        s.player(bh).gold(),
        bh_g2,
        "Break suppresses Jinada gold steal"
    );
}

#[test]
fn shadow_walk_fade_invis_stun_and_shard_friendly_shadow() {
    let (mut s, [bh, foe, ally]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::BOUNTY_HUNTER).at(ARENA_WEST),
            SeatSpec::dire(HeroId::PUDGE).at(east(ARENA_WEST, 400)),
            SeatSpec::radiant(HeroId::SVEN).at(east(ARENA_WEST, -200)),
        ])
        .build();
    s.hero(bh)
        .level(15)
        .learn(Ab::SHADOW_WALK, 4)
        .talent(TalentSlot(3))
        .hold();
    s.hero(foe).hold();
    s.hero(ally).hold();

    let ms0 = s.view(bh).move_speed;
    s.hero(bh).cast(Ab::SHADOW_WALK).until_cast();
    assert!(s.view(bh).has_effect(Ef::BOUNTY_HUNTER_WIND_WALK));
    s.wait_until(secs(1.0), "Shadow Walk fades into invisibility", |s| {
        s.view(bh).is_invisible()
    });
    assert!(s.view(bh).is_phased());
    assert_eq!(s.view(bh).move_speed, ms0.mul_ratio(118, 100));

    // Attacking out of Shadow Walk breaks invis and stuns target.
    s.hero(foe).at(east(ARENA_WEST, 100));
    s.hero(bh).attack(foe);
    s.wait_for_effect_end(bh, Ef::BOUNTY_HUNTER_WIND_WALK, secs(2.0));
    assert!(s.view(foe).is_stunned());

    // Shard: -5s Shadow Walk CD (15s -> 10s) and unlocks Friendly Shadow (ally hero only).
    s.hero(bh).shard().refresh_hero(true, true);
    s.hero(bh).cast(Ab::SHADOW_WALK).until_cast();
    let sw_cd = s.ticks_to_dur(s.view(bh).ability(Ab::SHADOW_WALK).cooldown_left);
    assert!(
        sw_cd > secs(9.5) && sw_cd <= secs(10.0),
        "Shard SW CD 10s, got {sw_cd:?}"
    );

    s.hero(bh)
        .try_cast_on(Ab::FRIENDLY_SHADOW, foe)
        .expect_any_rejected();
    assert!(!s.view(foe).has_effect(Ef::BOUNTY_HUNTER_WIND_WALK));

    s.hero(bh).cast_on(Ab::FRIENDLY_SHADOW, ally).until_cast();
    s.wait_until(
        secs(1.0),
        "Ally becomes invisible from Friendly Shadow",
        |s| s.view(ally).has_effect(Ef::BOUNTY_HUNTER_WIND_WALK) && s.view(ally).is_invisible(),
    );
}

#[test]
fn friendly_shadow_cooldown_scales_with_shadow_walk_rank() {
    let (mut s, [bh, _foe, ally]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::BOUNTY_HUNTER).at(ARENA_WEST),
            SeatSpec::dire(HeroId::PUDGE).at(east(ARENA_WEST, 650)),
            SeatSpec::radiant(HeroId::SVEN).at(east(ARENA_WEST, 200)),
        ])
        .build();
    s.hero(bh).level(12).shard().hold();
    s.hero(ally).hold();

    for (rank, expected_secs) in [(1, 13.0), (2, 12.0), (3, 11.0), (4, 10.0)] {
        s.hero(bh)
            .learn(Ab::SHADOW_WALK, 1)
            .refresh_hero(true, true)
            .cast_on(Ab::FRIENDLY_SHADOW, ally)
            .until_cast();
        assert!(s.view(ally).has_effect(Ef::BOUNTY_HUNTER_WIND_WALK));
        let cd = s.ticks_to_dur(s.view(bh).ability(Ab::FRIENDLY_SHADOW).cooldown_left);
        assert!(
            (cd.as_secs_f64() - expected_secs).abs() < 0.2,
            "Friendly Shadow at Shadow Walk rank {rank}: expected {expected_secs}s, got {cd:?}"
        );
    }
}

#[test]
fn track_pierces_bkb_true_sight_amp_and_kill_gold_plus_big_game_hunter() {
    let (mut s, [bh, foe]) = TestServer::arena_duel_at(HeroId::BOUNTY_HUNTER, HeroId::PUDGE, 400);
    s.hero(bh)
        .level(18)
        .learn(Ab::SHURIKEN_TOSS, 4)
        .learn(Ab::TRACK, 3)
        .talent(TalentSlot(2))
        .control(bh, bota_proto::ControlKind::Disarm, secs(30.0))
        .hold();
    s.hero(foe)
        .item("item_black_king_bar")
        .item(ItemId::SHADOW_BLADE)
        .use_item("item_black_king_bar")
        .until_completed()
        .control(foe, bota_proto::ControlKind::Disarm, secs(30.0))
        .hold();
    assert!(s.view(foe).is_debuff_immune());

    // Track pierces BKB, then foe goes invisible under fog -> Radiant still sees invisible foe!
    s.hero(bh).cast_on(Ab::TRACK, foe).until_cast();
    assert!(
        s.view_of(bh)
            .seat_hero(foe)
            .expect("tracked foe visible")
            .has_effect(Ef::BOUNTY_HUNTER_TRACK)
    );
    s.all_vision(false);
    s.hero(foe)
        .use_item(ItemId::SHADOW_BLADE)
        .until_completed()
        .hold();
    s.wait_until(secs(1.5), "foe turns invisible", |s| {
        s.view(foe).is_invisible()
    });
    assert!(
        s.view_of(bh).seat_hero(foe).is_some(),
        "Track reveals invisible target to casting team: foe_effects={:?}, foe_bkb={}, bh_units={:?}",
        s.view(foe).effects,
        s.view(foe).is_debuff_immune(),
        s.view_of(bh)
            .units()
            .map(|u| (u.id, u.hero))
            .collect::<Vec<_>>()
    );

    // Kill Tracked foe with Shuriken Toss -> Track gold (290) + Big Game Hunter (+20%) > 500g.
    s.hero(foe).set_pools(1, 100);
    let g0 = s.player(bh).gold();
    s.hero(bh).cast_on(Ab::SHURIKEN_TOSS, foe).until_cast();
    s.wait_for_death(foe, secs(2.0));
    let gained = s.player(bh).gold() - g0;
    assert!(
        gained > 500,
        "Tracked kill + Big Game Hunter > 500g, got {gained}"
    );
}

#[test]
fn track_pays_unreliable_gold() {
    let payout = |track: bool| {
        // Place 3 richer Dire teammates so `foe` is #4 net worth (isolates pure Track payout from Big Game Hunter).
        let (mut s, [bh, foe, ally, d1, d2, d3]) = TestServer::builder()
            .arena_defaults()
            .seats([
                SeatSpec::radiant(HeroId::BOUNTY_HUNTER).at(ARENA_WEST),
                SeatSpec::dire(HeroId::PUDGE).at(east(ARENA_WEST, 400)),
                SeatSpec::radiant(HeroId::LION).at(offset(ARENA_WEST, 400, 100)),
                SeatSpec::dire(HeroId::SVEN).at(east(ARENA_WEST, 2000)),
                SeatSpec::dire(HeroId::SVEN).at(east(ARENA_WEST, 2100)),
                SeatSpec::dire(HeroId::SVEN).at(east(ARENA_WEST, 2200)),
            ])
            .build();
        for rich in [d1, d2, d3] {
            s.hero(rich).add_gold(5000).hold();
        }
        s.hero(bh)
            .level(18)
            .learn(Ab::SHURIKEN_TOSS, 4)
            .learn(Ab::TRACK, 3)
            .control(bh, bota_proto::ControlKind::Disarm, secs(30.0))
            .control(ally, bota_proto::ControlKind::Disarm, secs(30.0))
            .control(foe, bota_proto::ControlKind::Disarm, secs(30.0))
            .hold();
        s.hero(foe).hold();
        s.hero(ally).hold();

        if track {
            s.hero(bh).cast_on(Ab::TRACK, foe).until_cast();
            assert!(
                s.view_of(bh)
                    .seat_hero(foe)
                    .expect("tracked foe visible")
                    .has_effect(Ef::BOUNTY_HUNTER_TRACK)
            );
        }
        let rel_before = [
            s.player(bh).reliable_gold.expect("rel"),
            s.player(ally).reliable_gold.expect("rel"),
        ];
        let unrel_before = [
            s.player(bh).unreliable_gold().expect("unrel"),
            s.player(ally).unreliable_gold().expect("unrel"),
        ];
        s.hero(foe).set_pools(1, 100);
        s.hero(bh).cast_on(Ab::SHURIKEN_TOSS, foe).until_cast();
        s.wait_for_death(foe, secs(2.0));
        // Track gold is strictly unreliable (reliable gold delta == bounty only, same for both runs).
        let rel_delta = [
            s.player(bh).reliable_gold.expect("rel") - rel_before[0],
            s.player(ally).reliable_gold.expect("rel") - rel_before[1],
        ];
        let unrel_delta = [
            s.player(bh).unreliable_gold().expect("unrel") - unrel_before[0],
            s.player(ally).unreliable_gold().expect("unrel") - unrel_before[1],
        ];
        (rel_delta, unrel_delta)
    };
    let (rel_plain, unrel_plain) = payout(false);
    let (rel_track, unrel_track) = payout(true);
    assert_eq!(rel_track, rel_plain, "Track must pay zero reliable gold");
    assert_eq!(
        [
            unrel_track[0] - unrel_plain[0],
            unrel_track[1] - unrel_plain[1]
        ],
        [240, 120],
        "Track credits +240 unreliable to killer and +120 unreliable to nearby ally"
    );
}

#[test]
fn shuriken_range_scaling_track_preserves_invis_and_big_game_hunter_top3() {
    let (mut s, [bh, foe, ally]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::BOUNTY_HUNTER).at(ARENA_WEST),
            SeatSpec::dire(HeroId::PUDGE).at(east(ARENA_WEST, 450)),
            SeatSpec::radiant(HeroId::SVEN).at(east(ARENA_WEST, -200)),
        ])
        .build();
    s.hero(bh)
        .level(18)
        .learn(Ab::SHURIKEN_TOSS, 1)
        .learn(Ab::SHADOW_WALK, 4)
        .learn(Ab::TRACK, 3)
        .shard()
        .control(bh, bota_proto::ControlKind::Disarm, secs(30.0))
        .control(foe, bota_proto::ControlKind::Disarm, secs(30.0))
        .hold();
    s.hero(foe).item(ItemId::HEART).hold();
    // Shuriken Toss range scales L1 (375u) -> L4 (525u) -> Scepter (600u), verified causally.
    assert_eq!(s.view(bh).ability(Ab::SHURIKEN_TOSS).range, Some(375));
    s.hero(bh).cast_on(Ab::SHURIKEN_TOSS, foe).until_cast();
    assert!(
        s.view(bh).pos.x > ARENA_WEST.x,
        "L1 Shuriken (375u) walks closer from 450u"
    );
    s.hero(bh)
        .hold()
        .learn(Ab::SHURIKEN_TOSS, 3)
        .refresh_hero(true, true)
        .at(ARENA_WEST)
        .hold();
    let bh_l4_start = s.view(bh).pos;
    s.hero(bh).cast_on(Ab::SHURIKEN_TOSS, foe).until_cast();
    assert_eq!(
        s.view(bh).pos,
        bh_l4_start,
        "L4 Shuriken (525u) casts from ~440u without moving"
    );
    s.hero(foe).at(east(ARENA_WEST, 580)).hold();
    s.hero(bh)
        .hold()
        .refresh_hero(true, true)
        .at(ARENA_WEST)
        .hold();
    let bh_l4_far = s.view(bh).pos;
    s.hero(bh).cast_on(Ab::SHURIKEN_TOSS, foe).until_cast();
    assert!(
        s.view(bh).pos.x > bh_l4_far.x,
        "L4 Shuriken (525u) walks closer from ~570u"
    );
    s.hero(bh)
        .hold()
        .scepter()
        .refresh_hero(true, true)
        .at(ARENA_WEST)
        .hold();
    let bh_scep_start = s.view(bh).pos;
    s.hero(bh).cast_on(Ab::SHURIKEN_TOSS, foe).until_cast();
    assert_eq!(
        s.view(bh).pos,
        bh_scep_start,
        "Scepter Shuriken (600u) casts from ~570u without moving"
    );
    s.hero(foe).at(east(ARENA_WEST, 450)).hold();

    // Casting Track or Friendly Shadow while invisible does NOT break Shadow Walk.
    s.hero(bh).cast(Ab::SHADOW_WALK).until_cast();
    s.wait_until(secs(1.0), "Shadow Walk fades", |s| {
        s.view(bh).is_invisible()
    });
    s.hero(bh).cast_on(Ab::TRACK, foe).until_cast();
    assert!(
        s.view_of(bh)
            .seat_hero(foe)
            .expect("tracked foe visible")
            .has_effect(Ef::BOUNTY_HUNTER_TRACK)
    );
    assert!(
        s.view(bh).is_invisible(),
        "Track preserves Shadow Walk invisibility"
    );
    s.hero(bh).cast_on(Ab::FRIENDLY_SHADOW, ally).until_cast();
    assert!(
        s.view(bh).is_invisible(),
        "Friendly Shadow preserves Shadow Walk invisibility"
    );

    // Big Game Hunter awards +20% on top-3 net worth enemies, NOT on #4 net worth enemy.
    let kill_gold = |foe_is_top3: bool| {
        let (mut st, [b, f, d1, d2, d3]) = TestServer::builder()
            .arena_defaults()
            .seats([
                SeatSpec::radiant(HeroId::BOUNTY_HUNTER).at(ARENA_WEST),
                SeatSpec::dire(HeroId::PUDGE).at(east(ARENA_WEST, 350)),
                SeatSpec::dire(HeroId::SVEN).at(east(ARENA_WEST, 2000)),
                SeatSpec::dire(HeroId::SVEN).at(east(ARENA_WEST, 2100)),
                SeatSpec::dire(HeroId::SVEN).at(east(ARENA_WEST, 2200)),
            ])
            .build();
        st.hero(b).level(18).learn(Ab::SHURIKEN_TOSS, 4).hold();
        if foe_is_top3 {
            st.hero(f).add_gold(5000);
        } else {
            for rich in [d1, d2, d3] {
                st.hero(rich).add_gold(5000);
            }
        }
        st.set_hp(f, 10);
        let g0 = st.player(b).gold();
        st.hero(b).cast_on(Ab::SHURIKEN_TOSS, f).until_cast();
        st.wait_for_death(f, secs(2.0));
        st.player(b).gold() - g0
    };
    assert!(
        kill_gold(true) > kill_gold(false),
        "Big Game Hunter boosts kill gold on top-3 enemy but not #4"
    );
}

#[test]
fn manual_jinada_waits_for_the_previous_attack_cycle() {
    let (mut s, [bh, foe]) = TestServer::arena_duel_at(HeroId::BOUNTY_HUNTER, HeroId::PUDGE, 120);
    s.hero(foe).add_gold(500).hold();
    let m = s.checkpoint();
    s.hero(bh).attack(foe);
    s.wait_until(secs(2.0), "first normal attack lands", |s| {
        s.events_for(bh)
            .since(m)
            .damaged(foe)
            .by_source_seat(bh)
            .by_attack()
            .total()
            > 0
    });
    // Learn Jinada mid-cooldown and manually cast -> waits for attack cooldown (does not instant-proc).
    let g0 = s.player(bh).gold();
    s.hero(bh).learn(Ab::JINADA, 1);
    let _ = s.hero(bh).try_cast_on(Ab::JINADA, foe);
    s.advance(ms(150));
    assert_eq!(
        s.player(bh).gold(),
        g0,
        "manual Jinada waits for attack cycle"
    );
    assert!(s.view(bh).ability_ready(Ab::JINADA));
}

#[test]
fn jinada_procs_only_while_its_autocast_is_on_and_a_silence_does_not_stop_it() {
    let gold_stolen = |auto: bool, silenced: bool| {
        let (mut s, [bh, foe]) =
            TestServer::arena_duel_at(HeroId::BOUNTY_HUNTER, HeroId::PUDGE, 120);
        s.hero(bh).level(25).learn(Ab::JINADA, 4).hold();
        s.hero(foe).add_gold(500).hold();
        if !auto {
            s.hero(bh).toggle_auto(Ab::JINADA);
        }
        if silenced {
            s.hero(foe)
                .item("item_orchid")
                .use_item_on("item_orchid", bh);
            s.wait_for_status(bh, bota_proto::StatusFlags::SILENCED, secs(1.0));
        }
        let g0 = s.player(bh).gold();
        let m = s.checkpoint();
        s.hero(bh).attack(foe);
        s.wait_until(secs(2.0), "BH attack lands", |s| {
            s.events_for(bh)
                .since(m)
                .damaged(foe)
                .by_source_seat(bh)
                .by_attack()
                .total()
                > 0
        });
        s.hero(bh).hold();
        s.player(bh).gold() - g0
    };
    assert_eq!(gold_stolen(true, false), 36);
    assert_eq!(gold_stolen(false, false), 0);
    assert_eq!(gold_stolen(true, true), 36);
}

#[test]
fn a_lotus_orb_sends_a_shuriken_back_as_the_original_strikes() {
    let (mut s, [bh, foe]) = TestServer::arena_duel_at(HeroId::BOUNTY_HUNTER, HeroId::PUDGE, 400);
    s.hero(bh).level(10).learn(Ab::SHURIKEN_TOSS, 4).hold();
    s.hero(foe)
        .item(ItemId::LOTUS_ORB)
        .use_item_on(ItemId::LOTUS_ORB, foe)
        .until_completed()
        .hold();

    let mark = s.checkpoint();
    s.hero(bh).cast_on(Ab::SHURIKEN_TOSS, foe).until_cast();
    s.wait_until(
        secs(3.0),
        "both original and reflected Shuriken strike",
        |s| {
            let sh = Inflictor::Ability(Ab::SHURIKEN_TOSS);
            s.events_for(bh).since(mark).damaged(foe).by(sh).total() > 0
                && s.events_for(bh).since(mark).damaged(bh).by(sh).total() > 0
        },
    );
}

#[test]
fn bounty_hunter_shuriken_toss_projected_as_in_flight_missile() {
    use bota_proto::AbilityId as Ab;
    use bota_proto::HeroId;
    use bota_proto::Inflictor;
    use bota_proto::Vec2;
    use bota_testkit::ScenarioBuilder;
    use bota_testkit::SeatSpec;
    use bota_testkit::arena_east;
    use bota_testkit::secs;
    const ARENA: Vec2 = Vec2::from_ints(8000, 5000);

    // 5. Bounty Hunter Shuriken Toss is projected as in-flight missile; Slardar Crush publishes 325u puddle ground zone.
    {
        let (mut sbh, [bh, axe]) = ScenarioBuilder::new()
            .arena_defaults()
            .seats([
                SeatSpec::radiant(HeroId::BOUNTY_HUNTER)
                    .at(ARENA)
                    .learn(Ab::SHURIKEN_TOSS, 1),
                SeatSpec::dire(HeroId::AXE).at(arena_east(340)),
            ])
            .build();
        let shuriken = Some(Inflictor::Ability(Ab::SHURIKEN_TOSS));
        let mbh = sbh.checkpoint();
        sbh.hero(bh).cast_on(Ab::SHURIKEN_TOSS, axe);
        let saw_missile = std::cell::Cell::new(false);
        sbh.wait_until(secs(1.2), "Shuriken flies and damages Axe", |s| {
            if s.view_of(bh)
                .projectiles
                .iter()
                .any(|p| p.inflictor == shuriken)
            {
                saw_missile.set(true);
            }
            s.events_for(bh)
                .since(mbh)
                .damaged(axe)
                .by(Inflictor::Ability(Ab::SHURIKEN_TOSS))
                .any()
        });
        assert!(saw_missile.get(), "Shuriken Toss missile visible in flight");
    }
}

#[test]
fn bounty_hunter_track_debuff_is_hidden_from_enemies() {
    use bota_proto::AbilityId;
    use bota_proto::EffectId;
    use bota_proto::HeroId;
    use bota_testkit::TestServer;
    use bota_testkit::arena_east;
    use bota_testkit::secs;

    let (mut s, [bh, axe]) = TestServer::arena_duel_at(HeroId::BOUNTY_HUNTER, HeroId::AXE, 350);
    s.hero(bh).level(6).skills(&[(AbilityId::TRACK, 1)]);
    s.hero(axe)
        .root_self(secs(10.0))
        .disarm_self(secs(10.0))
        .at(arena_east(350));
    s.hero(bh).cast_on(AbilityId::TRACK, axe).until_cast();
    let axe_id = s.entity_of(bh, axe).unwrap();
    s.wait_until(secs(1.0), "Radiant sees Track on Axe", |s| {
        s.view_of(bh).unit(axe_id).is_some_and(|u| {
            u.effects
                .iter()
                .any(|e| e.id == EffectId::BOUNTY_HUNTER_TRACK)
        })
    });
    assert!(!s.view(axe).has_effect(EffectId::BOUNTY_HUNTER_TRACK));
}

#[test]
fn bounty_hunter_track_pays_bonus_gold_when_tracked_enemy_is_denied() {
    use bota_proto::AbilityId;
    use bota_proto::EffectId;
    use bota_proto::EventKind;
    use bota_proto::HeroId;
    use bota_proto::ItemId;
    use bota_proto::Vec2;
    use bota_testkit::ScenarioBuilder;
    use bota_testkit::SeatSpec;
    use bota_testkit::secs;
    const OPEN_MID: Vec2 = Vec2::from_ints(8400, 8400);

    let (mut s, [bh, qop, axe, sven]) = ScenarioBuilder::new()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::BOUNTY_HUNTER)
                .at(OPEN_MID)
                .level(6)
                .learn(AbilityId::TRACK, 1),
            SeatSpec::radiant(HeroId::QUEEN_OF_PAIN)
                .at(OPEN_MID + Vec2::from_ints(0, 250))
                .learn(AbilityId::SHADOW_STRIKE, 1),
            SeatSpec::dire(HeroId::AXE).at(OPEN_MID + Vec2::from_ints(350, 0)),
            SeatSpec::dire(HeroId::SVEN).at(OPEN_MID + Vec2::from_ints(450, 0)),
        ])
        .build();
    s.hero(axe)
        .root_self(secs(15.0))
        .disarm_self(secs(15.0))
        .at(OPEN_MID + Vec2::from_ints(350, 0));
    s.hero(sven)
        .root_self(secs(15.0))
        .at(OPEN_MID + Vec2::from_ints(430, 0));
    s.hero(bh).cast_on(AbilityId::TRACK, axe).until_cast();
    s.hero(qop)
        .cast_on(AbilityId::SHADOW_STRIKE, axe)
        .until_cast();
    s.wait_for_effect(axe, EffectId::QOP_SHADOW_STRIKE, secs(1.2));

    s.hero(bh).at(OPEN_MID + Vec2::from_ints(-400, 0));
    s.hero(qop).at(OPEN_MID + Vec2::from_ints(-400, 250));
    s.hero(sven).item(ItemId::RAPIER);
    s.hero(axe).set_pools(15, 100);
    let gold0 = s.player(bh).gold.unwrap();
    let mark = s.checkpoint();
    s.hero(sven).attack(axe);
    s.wait_until(secs(2.0), "Sven denies Axe", |s| {
        s.events_for(sven)
            .since(mark)
            .all()
            .any(|e| matches!(e.kind, EventKind::Died { denied: true, .. }))
    });
    let expected = bota_core::heroes::bounty_hunter::data::BOUNTY_HUNTER_TRACK_V
        .bonus_gold_self
        .first()
        .int();
    assert!(s.player(bh).gold.unwrap() - gold0 >= expected);
}

#[test]
fn bounty_hunter_shuriken_toss_is_disjointable_by_blink() {
    use bota_proto::AbilityId;
    use bota_proto::HeroId;
    use bota_proto::Inflictor;
    use bota_testkit::TestServer;
    use bota_testkit::arena_east;
    use bota_testkit::secs;

    let (mut s, [bh, axe]) = TestServer::arena_duel_at(HeroId::BOUNTY_HUNTER, HeroId::AXE, 360);
    s.hero(bh).skills(&[(AbilityId::SHURIKEN_TOSS, 1)]);
    s.hero(axe)
        .item("item_blink")
        .disarm_self(secs(10.0))
        .stop()
        .at(arena_east(360));
    let shuriken = Some(Inflictor::Ability(AbilityId::SHURIKEN_TOSS));
    s.hero(bh)
        .cast_on(AbilityId::SHURIKEN_TOSS, axe)
        .until_cast();
    s.wait_until(secs(1.0), "Shuriken projectile in flight", |s| {
        s.view_of(bh)
            .projectiles
            .iter()
            .any(|p| p.inflictor == shuriken)
    });
    let mark = s.checkpoint();
    s.hero(axe)
        .use_item_on("item_blink", arena_east(1060))
        .until_cast();
    s.advance(secs(1.5));
    assert_eq!(
        s.ability_damage_since(axe, mark, AbilityId::SHURIKEN_TOSS, axe),
        0
    );
}

#[test]
fn bounty_hunter_track_can_target_spirit_bear() {
    use bota_proto::AbilityId;
    use bota_proto::EffectId;
    use bota_proto::HeroId;
    use bota_proto::UnitKind;
    use bota_testkit::TestServer;
    use bota_testkit::arena_east;
    use bota_testkit::ms;
    use bota_testkit::secs;

    let (mut s, [bh, ld]) =
        TestServer::arena_duel_at(HeroId::BOUNTY_HUNTER, HeroId::LONE_DRUID, 300);
    s.hero(bh).level(6).skills(&[(AbilityId::TRACK, 1)]);
    s.hero(ld)
        .root_self(secs(15.0))
        .disarm_self(secs(15.0))
        .at(arena_east(300));
    s.hero(ld).cast(AbilityId::SPIRIT_BEAR).until_cast();
    s.wait_until(secs(1.5), "Spirit Bear visible", |s| {
        s.view_of(bh)
            .units
            .iter()
            .any(|u| u.kind == UnitKind::CreepHero)
    });
    let bear = s
        .view_of(bh)
        .units
        .iter()
        .find(|u| u.kind == UnitKind::CreepHero)
        .unwrap()
        .id;
    s.hero(bh).cast_on(AbilityId::TRACK, bear).until_cast();
    s.advance(ms(500));
    let tracked = s
        .view_of(bh)
        .unit(bear)
        .unwrap()
        .effects
        .iter()
        .any(|e| e.id == EffectId::BOUNTY_HUNTER_TRACK);
    assert!(tracked);
}

#[test]
fn shuriken_toss_equal_distance_bounce_breaks_ties_by_seed_not_slot() {
    use bota_proto::AbilityId;
    use bota_proto::EventKind;
    use bota_proto::HeroId;
    use bota_proto::Inflictor;
    use bota_proto::Vec2;
    use bota_testkit::ScenarioBuilder;
    use bota_testkit::SeatSpec;
    use bota_testkit::secs;
    const OPEN_MID: Vec2 = Vec2::from_ints(8400, 8400);

    let mut sven_hits = 0usize;
    let mut viper_hits = 0usize;
    for seed in 1u8..=20 {
        let (mut s, [bh, axe, sven, viper]) = ScenarioBuilder::new()
            .arena_defaults()
            .master_key([seed; 32])
            .seats([
                SeatSpec::radiant(HeroId::BOUNTY_HUNTER)
                    .at(OPEN_MID)
                    .level(6)
                    .learn(AbilityId::SHURIKEN_TOSS, 1)
                    .learn(AbilityId::TRACK, 1),
                SeatSpec::dire(HeroId::AXE).at(OPEN_MID + Vec2::from_ints(200, 0)),
                SeatSpec::dire(HeroId::SVEN).at(OPEN_MID + Vec2::from_ints(200, 650)),
                SeatSpec::dire(HeroId::VIPER).at(OPEN_MID + Vec2::from_ints(200, -650)),
            ])
            .build();
        s.wtf(true);
        for (seat, pos) in [
            (axe, OPEN_MID + Vec2::from_ints(200, 0)),
            (sven, OPEN_MID + Vec2::from_ints(200, 650)),
            (viper, OPEN_MID + Vec2::from_ints(200, -650)),
        ] {
            s.hero(seat)
                .root_self(secs(15.0))
                .disarm_self(secs(15.0))
                .at(pos);
        }
        s.hero(bh).cast_on(AbilityId::TRACK, sven).until_cast();
        s.hero(bh).cast_on(AbilityId::TRACK, viper).until_cast();
        let sven_id = s.entity_of(bh, sven).unwrap();
        let viper_id = s.entity_of(bh, viper).unwrap();
        let mark = s.checkpoint();
        s.hero(bh)
            .cast_on(AbilityId::SHURIKEN_TOSS, axe)
            .until_cast();
        s.advance(secs(1.5));
        let first = s
            .events_for(bh)
            .since(mark)
            .all()
            .find_map(|e| match e.kind {
                EventKind::Damaged {
                    target,
                    inflictor: Some(Inflictor::Ability(AbilityId::SHURIKEN_TOSS)),
                    ..
                } if target == sven_id || target == viper_id => Some(target),
                _ => None,
            });
        if first == Some(sven_id) {
            sven_hits += 1;
        } else {
            viper_hits += 1;
        }
    }
    assert!(
        sven_hits > 0 && viper_hits > 0,
        "sven={sven_hits}, viper={viper_hits}"
    );
}

/// M16 / heroes-01 H01-057 & H01-208: Scepter must NOT increase Bounty Hunter Shuriken Toss CD to 6s
/// (stays 5s) and must NOT halve Ember Spirit Activate Fire Remnant mana cost to 75 (stays 150).
#[test]
fn bh_scepter_shuriken_cd_stays_5s_and_ember_scepter_remnant_stays_150_mana() {
    use bota_proto::AbilityId;
    use bota_proto::HeroId;
    use bota_testkit::Seat;
    use bota_testkit::TestServer;
    use bota_testkit::secs;

    let (mut s, [bh, ember, axe]) = TestServer::arena([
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

    s.hero(bh)
        .cast_on(AbilityId::SHURIKEN_TOSS, axe)
        .until_cast();
    assert_eq!(
        s.view(bh)
            .ability_cooldown_remaining(AbilityId::SHURIKEN_TOSS),
        secs(5.0),
        "Dota 7.42a: Scepter BH Shuriken CD must stay 5.0s when it starts"
    );
    assert_eq!(
        s.view(ember)
            .ability(AbilityId::ACTIVATE_FIRE_REMNANT)
            .mana_cost,
        Some(150),
        "Dota 7.42a: Ember Activate Fire Remnant must stay 150 mana"
    );
}
