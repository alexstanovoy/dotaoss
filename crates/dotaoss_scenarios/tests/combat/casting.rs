//! Casting lifecycle, Dota 7.42a turn-to-cast timing curves, banish & forced-motion
//! arbitration, and channel / Echo Shell / Soulbind rules.

use dotaoss_scenarios::Build as _;
use std::time::Duration;

use dotaoss_client_sdk::IssuedOrder;
use dotaoss_core::{DOTA_ID, facing_gap, facing_towards, fountain_pos, map_of};
use dotaoss_proto::{
    AbilityId, AbilitySlot, Angle, ControlKind, EffectId, EventKind, Fixed, ForcedPhase, HeroId,
    ItemId, ItemSlot, Order, RejectReason, StatusFlags, Target, Team, Vec2,
};
use dotaoss_testkit::{
    ARENA_EAST, ARENA_WEST, DurationExt, Seat, TestServer, arena_east, arena_offset, dist,
    facing_gap_deg, offset,
};

fn target_at_relative_angle(pos: Vec2, facing: Angle, degrees: i32, radius: f64) -> Vec2 {
    let base_rad = f64::from(facing.brads) * std::f64::consts::TAU / 65_536.0;
    let rad = base_rad + f64::from(degrees).to_radians();
    Vec2::from_ints(
        pos.x.to_int() + (radius * rad.cos()).round() as i32,
        pos.y.to_int() + (radius * rad.sin()).round() as i32,
    )
}

/// Whole simulation ticks in an elapsed game time: the clock stands on the 30 Hz tick grid, so
/// the nearest tick is the exact count (a difference of two clock readings rounds by a nanosecond).
fn whole_ticks(elapsed: Duration) -> u128 {
    let rate = u128::from(dotaoss_core::rules::TICKS_PER_SECOND);
    (elapsed.as_nanos() * rate + 500_000_000) / 1_000_000_000
}

fn measure_blink_delay(hero: HeroId, degrees: i32) -> Duration {
    let (mut s, [seat]) = TestServer::arena([Seat::rad(hero).item(ItemId::BLINK_DAGGER)])
        .facing_each_other()
        .build();
    let u = *s.view(seat);
    let dest = target_at_relative_angle(u.pos, u.facing, degrees, 700.0);
    let t0 = s.game_time();
    s.hero(seat)
        .use_item_on(ItemId::BLINK_DAGGER, dest)
        .until_cast();
    s.game_time() - t0
}

#[test]
fn casting_mana_gates_learning_points_and_raze_shared_leveling() {
    let (mut s, [sf, foe]) = TestServer::arena([
        Seat::rad(HeroId::SHADOW_FIEND),
        Seat::dire(HeroId::PUDGE).at(ARENA_EAST),
    ])
    .facing_each_other()
    .build();

    // Level 1 SF learning Shadowraze Near levels all three Razes at once and emits zero casts.
    s.measure(sf, |s| {
        s.hero(sf).learn_ability_order(AbilityId::RAZE_NEAR);
    })
    .casts()
    .assert_none();
    for raze in [
        AbilityId::RAZE_NEAR,
        AbilityId::RAZE_MID,
        AbilityId::RAZE_FAR,
    ] {
        assert_eq!(s.view(sf).ability_level(raze), Some(1));
    }
    s.hero(sf)
        .try_order(Order::Learn {
            slot: AbilitySlot::of::<0>(),
        })
        .expect_rejected(RejectReason::CannotLearn);

    // Ultimate Requiem cannot be learned at level 2.
    s.hero(sf).level(2);
    let ult_slot = s.view(sf).ability_slot(AbilityId::REQUIEM);
    s.hero(sf)
        .try_order(Order::Learn { slot: ult_slot })
        .expect_rejected(RejectReason::CannotLearn);

    // Wrong target kind on no-target Shadowraze is refused.
    s.hero(sf)
        .try_cast_on(AbilityId::RAZE_NEAR, foe)
        .expect_rejected(RejectReason::WrongTargetKind);

    // Zero mana refuses cast cleanly and emits no cast event.
    s.measure(sf, |s| {
        s.hero(sf).set_pools(100, 0);
        s.hero(sf)
            .try_cast(AbilityId::RAZE_NEAR)
            .expect_rejected(RejectReason::NotEnoughMana);
        s.advance(200.ms());
    })
    .casts()
    .assert_none();
}

#[test]
fn out_of_reach_cast_walks_in_without_swinging_overrides_order_and_aborts_on_cancel_or_death() {
    let (mut s, [sven, foe]) = TestServer::arena([
        Seat::rad(HeroId::SVEN)
            .level(6)
            .learn(AbilityId::STORM_BOLT, 4),
        Seat::dire(HeroId::PUDGE).east(950),
    ])
    .facing_each_other()
    .build();

    let blocker = s.spawn_demo_melee_creep(sven, Team::Dire, arena_east(120));
    let log = s.measure(sven, |s| {
        s.hero(sven).move_to(arena_east(-400));
        s.hero(sven)
            .cast_on(AbilityId::STORM_BOLT, foe)
            .until_cast();
    });
    log.damaged(blocker).assert_none();
    log.casts().ability(AbilityId::STORM_BOLT).assert_any();

    // Cancel during cast point -> no cast committed, no mana spent.
    s.hero(sven).refresh_hero(true, true).at(ARENA_WEST);
    s.hero(foe).at(arena_east(400));
    let mp0 = s.view(sven).mana;
    s.measure(sven, |s| {
        s.hero(sven).cast_on(AbilityId::STORM_BOLT, foe);
        s.advance(60.ms());
        s.hero(sven).stop();
        s.advance(500.ms());
    })
    .casts()
    .ability(AbilityId::STORM_BOLT)
    .assert_none();
    assert_eq!(s.view(sven).mana, mp0, "cancelled cast spends zero mana");

    // Target dies while walking into range -> cast abandoned at zero mana cost.
    s.hero(foe).at(arena_east(1100));
    s.measure(sven, |s| {
        s.hero(sven).cast_on(AbilityId::STORM_BOLT, foe);
        s.advance(200.ms());
        s.hero(foe).suicide();
        s.advance(1.s());
    })
    .casts()
    .ability(AbilityId::STORM_BOLT)
    .assert_none();
    assert_eq!(s.view(sven).mana, mp0, "dead target abandons cast cleanly");
}

#[test]
fn instant_zero_point_cast_fires_mid_swing_and_dismember_channel_lifecycle() {
    let (mut s, [pudge, foe]) = TestServer::arena([
        Seat::rad(HeroId::PUDGE)
            .level(6)
            .skills(&[(AbilityId::ROT, 1), (AbilityId::DISMEMBER, 1)]),
        Seat::dire(HeroId::SVEN).east(120).level(6),
    ])
    .build();

    // 1. Zero-cast-point Rot toggles immediately mid-attack-windup.
    s.hero(pudge).attack(foe);
    s.wait_until(0.5.s(), "Pudge enters attack windup", |s| {
        s.view(pudge).action.is_some()
    });
    let t0 = s.game_time();
    s.hero(pudge).cast(AbilityId::ROT).until_cast();
    assert!(s.game_time() - t0 <= 100.ms());
    s.hero(pudge).cast(AbilityId::ROT).until_cast();

    // 2. Dismember channels on enemy hero for ~3.0s and releases cleanly.
    s.hero(pudge).refresh_hero(true, true).stop();
    s.hero(foe).set_pools(100, 100);
    s.hero(pudge)
        .cast_on(AbilityId::DISMEMBER, foe)
        .until_cast();
    let ch_start = s.game_time();
    assert!(s.view(pudge).is_channeling());
    s.expect_status(foe, StatusFlags::STUNNED);
    s.wait_for_channel_end(pudge, 4.5.s());
    let ch_dur = s.game_time() - ch_start;
    assert!(
        (2.7.s()..=3.3.s()).contains(&ch_dur),
        "Dismember hero channel must last ~3.0s, got {ch_dur:?}"
    );
    s.expect_no_status(foe, StatusFlags::STUNNED);

    // 3. Stun on Pudge interrupts Dismember immediately and releases target.
    s.hero(pudge).refresh_hero(true, true);
    s.hero(foe).set_pools(100, 100);
    s.hero(pudge)
        .cast_on(AbilityId::DISMEMBER, foe)
        .until_cast();
    assert!(s.view(pudge).is_channeling());
    s.hero(foe).stun(pudge, 1.s());
    s.wait_until(0.5.s(), "stun interrupts Dismember", |s| {
        !s.view(pudge).is_channeling() && !s.view(foe).has_status(StatusFlags::STUNNED)
    });

    // 4. Target displaced out of break range breaks Dismember channel.
    s.wait_for_status_end(pudge, StatusFlags::STUNNED, 1.5.s());
    s.hero(pudge).refresh_hero(true, true);
    s.hero(foe).set_pools(100, 100);
    s.hero(pudge)
        .cast_on(AbilityId::DISMEMBER, foe)
        .until_cast();
    assert!(s.view(pudge).is_channeling());
    s.hero(foe).at(arena_east(1500));
    s.wait_for_channel_end(pudge, 0.5.s());
}

#[test]
fn soulbind_skips_invulnerable_partner() {
    let (mut s, [gs, e1, e2]) = TestServer::arena([
        Seat::rad(HeroId::GRIMSTROKE)
            .level(6)
            .learn(AbilityId::SOULBIND, 1)
            .item(ItemId::DAGON),
        Seat::dire(HeroId::PUDGE).east(350),
        Seat::dire(HeroId::SVEN).east(450).item(ItemId::CYCLONE),
    ])
    .facing_each_other()
    .build();

    s.hero(gs).cast_on(AbilityId::SOULBIND, e1).until_cast();
    s.wait_for_effect(e1, EffectId::SOULBIND, 0.5.s());
    s.wait_for_effect(e2, EffectId::SOULBIND, 0.5.s());
    s.hero(e2).use_item_on(ItemId::CYCLONE, e2).until_cast();
    let log = s.measure(gs, |s| {
        s.hero(gs).use_item_on(ItemId::DAGON, e1).until_hit();
        s.advance(150.ms());
    });
    log.damaged(e1).by_item(ItemId::DAGON).assert_any();
    log.damaged(e2).by_item(ItemId::DAGON).assert_none();
}

#[test]
fn unit_vector_cast_reflects_from_echo_shell() {
    let (mut s, [muerta, target]) = TestServer::arena([
        Seat::rad(HeroId::MUERTA)
            .level(6)
            .learn(AbilityId::DEAD_SHOT, 1),
        Seat::dire(HeroId::PUDGE).east(350).item(ItemId::LOTUS_ORB),
    ])
    .build();

    s.hero(target)
        .use_item_on(ItemId::LOTUS_ORB, target)
        .until_cast();
    let log = s.measure(muerta, |s| {
        s.hero(muerta)
            .cast_vector(AbilityId::DEAD_SHOT, target, arena_offset(350, 200))
            .until_hit();
        s.wait_for_damage_on(muerta, muerta, 1.5.s());
    });
    log.damaged(muerta)
        .by_ability(AbilityId::DEAD_SHOT)
        .assert_any();
}

#[test]
fn blink_cast_start_matches_dota_742a_turn_curves_and_continues_turning_after_blink() {
    // Each measured Dota tick k (1-indexed from order tick) corresponds to k / 30 s.
    let cases: &[(HeroId, &[(i32, u32)])] = &[
        (
            HeroId::SHADOW_FIEND,
            &[
                (10, 1),
                (18, 1),
                (20, 2),
                (56, 2),
                (90, 3),
                (135, 3),
                (180, 4),
            ],
        ),
        (
            HeroId::JUGGERNAUT,
            &[
                (10, 1),
                (16, 1),
                (17, 2),
                (49, 2),
                (51, 3),
                (106, 4),
                (165, 5),
                (-170, 5),
            ],
        ),
        (
            HeroId::PUDGE,
            &[(20, 2), (45, 2), (60, 3), (112, 3), (135, 4), (157, 4)],
        ),
        (
            HeroId::MARS,
            &[(20, 2), (45, 2), (75, 3), (112, 3), (157, 4), (175, 4)],
        ),
        (
            HeroId::KEZ,
            &[(10, 1), (18, 1), (20, 2), (75, 2), (90, 3), (175, 3)],
        ),
    ];
    for &(hero, samples) in cases {
        for &(deg, expected_ticks) in samples {
            let got = measure_blink_delay(hero, deg);
            assert_eq!(
                whole_ticks(got),
                u128::from(expected_ticks),
                "{hero:?} blink at {deg} deg: got {got:?}"
            );
        }
    }

    // Hero continues turning toward blink aim after teleporting until aligned.
    let (mut s, [jug]) =
        TestServer::arena([Seat::rad(HeroId::JUGGERNAUT).item(ItemId::BLINK_DAGGER)]).build();
    let u0 = *s.view(jug);
    let dest = target_at_relative_angle(u0.pos, u0.facing, 180, 700.0);
    let aim_from_start = facing_towards(u0.pos, dest);
    s.hero(jug)
        .use_item_on(ItemId::BLINK_DAGGER, dest)
        .until_cast();
    let gap_deg = |s: &TestServer| {
        f64::from(facing_gap(s.view(jug).facing, aim_from_start)) * 360.0 / 65_536.0
    };
    assert!(
        gap_deg(&s) > 15.0,
        "180-deg blink fires while still turning"
    );
    s.advance(350.ms());
    assert!(gap_deg(&s) < 5.0, "hero finishes turning after teleporting");
}

#[test]
fn tp_scroll_and_meat_hook_follow_dota_742a_cast_start_turn_rules() {
    for &(deg, expected_ticks) in &[
        (20, 2),
        (53, 2),
        (56, 3),
        (114, 3),
        (120, 4),
        (173, 4),
        (180, 5),
    ] {
        let (mut s, [pudge]) = TestServer::arena([Seat::rad(HeroId::PUDGE)
            .level(6)
            .learn(AbilityId::MEAT_HOOK, 1)])
        .build();
        let (pos0, facing0) = (s.view(pudge).pos, s.view(pudge).facing);
        let aim = target_at_relative_angle(pos0, facing0, deg, 800.0);
        let t0 = s.game_time();
        s.hero(pudge).cast_on(AbilityId::MEAT_HOOK, aim);
        s.wait_until(1.s(), "Meat Hook cast point opens", |s| {
            s.view(pudge).is_casting()
        });
        let got = s.game_time() - t0;
        assert_eq!(
            whole_ticks(got),
            expected_ticks,
            "Meat Hook at {deg} deg: got {got:?}"
        );
        if deg == 180 {
            assert!(facing_gap_deg(pos0, s.view(pudge).facing, aim) > 20.0);
            s.wait_until(
                0.5.s(),
                "Pudge finishes 180-deg turn during cast point",
                |s| facing_gap_deg(pos0, s.view(pudge).facing, aim) < 1.0,
            );
        }
    }

    let fnt = fountain_pos(map_of(DOTA_ID), Team::Radiant);
    let to_fnt_rad =
        f64::from(facing_towards(ARENA_WEST, fnt).brads) * std::f64::consts::TAU / 65_536.0;
    for &(deg, expected_ticks) in &[(36, 2), (51, 3), (106, 4), (180, 5)] {
        let (mut s, [jug]) = TestServer::arena([Seat::rad(HeroId::JUGGERNAUT)]).build();
        let face_rad = to_fnt_rad - f64::from(deg).to_radians();
        let look_at = offset(
            ARENA_WEST,
            (1000.0 * face_rad.cos()).round() as i32,
            (1000.0 * face_rad.sin()).round() as i32,
        );
        s.hero(jug).refresh_hero(true, true).face_toward(look_at);
        let t0 = s.game_time();
        s.hero(jug).order(Order::Use {
            slot: ItemSlot::TOWN_PORTAL,
            target: Target::None,
        });
        s.wait_until(1.s(), "TP channel starts", |s| {
            !s.view(jug).item_ready(ItemId::TOWN_PORTAL_SCROLL)
        });
        let got = s.game_time() - t0;
        assert_eq!(
            whole_ticks(got),
            expected_ticks,
            "Juggernaut TP at {deg} deg: got {got:?}"
        );
    }
}

#[test]
fn manta_phase_banish_sets_out_of_game_and_hides_from_enemies() {
    let (mut s, [sf, axe]) = TestServer::arena([
        Seat::rad(HeroId::SHADOW_FIEND).level(6).item(ItemId::MANTA),
        Seat::dire(HeroId::AXE)
            .east(150)
            .level(6)
            .learn(AbilityId::BERSERKERS_CALL, 4),
    ])
    .with_fog()
    .build();

    s.hero(sf).use_item(ItemId::MANTA);
    s.expect_status(sf, StatusFlags::OUT_OF_GAME);
    assert!(
        s.view_of(axe)
            .units_of_hero(HeroId::SHADOW_FIEND)
            .next()
            .is_none(),
        "Manta phase hides hero from enemy"
    );
    s.wait_for_status_end(sf, StatusFlags::OUT_OF_GAME, 0.5.s());
}

#[test]
fn tricks_of_the_trade_sets_out_of_game_and_completes_channel() {
    let (mut s, [riki, foe]) = TestServer::arena([
        Seat::rad(HeroId::RIKI)
            .level(6)
            .learn(AbilityId::TRICKS_OF_THE_TRADE, 4),
        Seat::dire(HeroId::PUDGE).east(150),
    ])
    .build();

    s.hero(riki)
        .cast_on(AbilityId::TRICKS_OF_THE_TRADE, ARENA_WEST)
        .until_cast();
    s.expect_status(riki, StatusFlags::OUT_OF_GAME);
    assert!(s.view(riki).is_channeling());
    s.wait_for_status_end(riki, StatusFlags::OUT_OF_GAME, 3.5.s());
    assert!(s.view(foe).hp < s.view(foe).max_hp);
}

#[test]
fn cyclone_projects_forced_height_and_is_dispelled_by_enemy_nullifier() {
    let (mut s, [rad, dire]) = TestServer::arena([
        Seat::rad(HeroId::SHADOW_FIEND)
            .item("item_nullifier")
            .item(ItemId::DAGON),
        Seat::dire(HeroId::PUDGE)
            .east(500)
            .items([ItemId::CYCLONE, ItemId::WIND_WAKER]),
    ])
    .build();

    // 1. Self-Cyclone projects Airborne ForcedView with positive height and blocks fresh casts/items.
    s.hero(dire).use_item_on(ItemId::CYCLONE, dire).until_cast();
    let forced = s
        .view(dire)
        .forced
        .expect("Cyclone must project ForcedView");
    assert!(forced.phase == ForcedPhase::Airborne && forced.height > Fixed::ZERO);
    s.measure(rad, |s| {
        // Dota refuses a unit order at an invulnerable unit unless its data reaches one.
        s.hero(rad)
            .try_use_item_on(ItemId::DAGON, dire)
            .allow_rejected();
        s.advance(150.ms());
    })
    .damaged(dire)
    .by_item(ItemId::DAGON)
    .assert_none();

    // 2. In-flight Nullifier dispels Cyclone early.
    s.wait_forced_move_end_within(dire, 3.s());
    s.hero(dire).refresh_hero(true, true);
    s.hero(rad)
        .stop()
        .refresh_hero(true, true)
        .use_item_on("item_nullifier", dire)
        .until_launched();
    s.hero(dire).use_item_on(ItemId::CYCLONE, dire).until_cast();
    assert!(s.view(dire).is_forced_moving());
    s.wait_forced_move_end_within(dire, 1.5.s());
    s.expect_no_status(dire, StatusFlags::INVULNERABLE);
}

#[test]
fn slark_pounce_leash_clamps_walk_and_breaks_on_cross_map_displacement() {
    let (mut s, [slark, foe]) = TestServer::arena([
        Seat::rad(HeroId::SLARK)
            .level(7)
            .learn(AbilityId::POUNCE, 4),
        Seat::dire(HeroId::PUDGE).east(220),
    ])
    .facing_each_other()
    .build();

    s.hero(slark).cast(AbilityId::POUNCE);
    s.wait_for_effect(foe, EffectId::POUNCE_LEASH, 1.5.s());
    let anchor = s.view(foe).pos;
    s.hero(foe).move_to(offset(anchor, 1500, 0));
    s.advance(1.5.s());
    s.observe(foe).pos.assert_within(
        anchor,
        dotaoss_testkit::Interval::data("Pounce leash_radius", Fixed::ZERO..=Fixed::from_int(400)),
    );
    s.expect_effect(foe, EffectId::POUNCE_LEASH);

    // Cross-map displacement breaks Pounce leash without rubber-banding.
    let far = Vec2::from_ints(2200, 2200);
    s.hero(foe).at(far);
    s.advance(100.ms());
    s.expect_no_effect(foe, EffectId::POUNCE_LEASH);
    s.observe(foe).pos.assert_eq(far);
}

/// On Dota 7.42a (build 6997), stunning during the slide leaves the same
/// landing as the unstunned control. Crystal Clone's hop_distance is 275.
#[test]
fn crystal_clone_finishes_its_hop_even_when_stunned_in_flight() {
    let (mut s, [cm, pudge]) = TestServer::arena([
        Seat::rad(HeroId::CRYSTAL_MAIDEN)
            .level(12)
            .shard()
            .passive(),
        Seat::dire(HeroId::PUDGE).east(1000).passive(),
    ])
    .facing_each_other()
    .build();
    s.hero(cm)
        .cast_on(AbilityId::CRYSTAL_CLONE, arena_east(400));
    s.wait_until(0.5.s(), "Crystal Clone airborne and moving", |s| {
        s.view(cm).pos.x > ARENA_WEST.x
            && s.view(cm).forced.is_some_and(|f| {
                f.inflictor == Some(dotaoss_proto::Inflictor::Ability(AbilityId::CRYSTAL_CLONE))
                    && f.phase == ForcedPhase::Airborne
            })
    });
    s.hero(pudge).stun(cm, 1.s());
    s.advance(200.ms());
    s.expect_status(cm, StatusFlags::STUNNED);
    assert!(
        s.view(cm).is_forced_moving(),
        "stun must not cancel Crystal Clone"
    );
    s.wait_forced_move_end(cm);
    s.expect_status(cm, StatusFlags::STUNNED);
    s.observe(cm).pos.assert_eq(arena_east(275));
}

#[test]
fn meat_hook_interrupts_pounce_while_stun_does_not() {
    let (mut s, [slark, pudge]) = TestServer::arena([
        Seat::rad(HeroId::SLARK)
            .level(7)
            .learn(AbilityId::POUNCE, 4),
        Seat::dire(HeroId::PUDGE)
            .east(1000)
            .level(7)
            .learn(AbilityId::MEAT_HOOK, 4),
    ])
    .facing_each_other()
    .build();

    s.hero(slark)
        .face_toward(arena_east(500))
        .cast(AbilityId::POUNCE);
    s.wait_until(0.5.s(), "Slark airborne in Pounce", |s| {
        s.view(slark).forced.is_some_and(|f| {
            f.inflictor == Some(dotaoss_proto::Inflictor::Ability(AbilityId::POUNCE))
                && f.phase == ForcedPhase::Airborne
        })
    });
    let pos_at_stun = s.view(slark).pos;
    s.hero(pudge).stun(slark, 1.s());
    s.advance(200.ms());
    s.expect_status(slark, StatusFlags::STUNNED);
    assert!(
        s.view(slark).is_forced_moving(),
        "stun must not cancel Pounce"
    );
    s.wait_forced_move_end(slark);
    s.expect_status(slark, StatusFlags::STUNNED);
    assert!(
        s.view(slark).pos.x > pos_at_stun.x + Fixed::from_int(300),
        "Slark finishes Pounce arc while stunned (stunned at {:?}, landed at {:?})",
        pos_at_stun,
        s.view(slark).pos,
    );
    s.observe(slark).pos.assert_eq(arena_east(700));

    // Meat Hook interrupts Slark Pounce and pulls Slark east toward Pudge.
    s.wait_for_status_end(slark, StatusFlags::STUNNED, 1.5.s());
    s.hero(slark)
        .refresh_hero(true, true)
        .at(ARENA_WEST)
        .face_toward(arena_east(-500));
    s.hero(pudge)
        .at(arena_east(300))
        .face_toward(slark)
        .cast_on(AbilityId::MEAT_HOOK, ARENA_WEST);
    s.advance(250.ms());
    s.hero(slark).cast(AbilityId::POUNCE);
    s.wait_until(1.5.s(), "Meat Hook pulls Slark east toward Pudge", |s| {
        s.view(slark).pos.x > ARENA_WEST.x + Fixed::from_int(100)
    });
}

#[test]
fn force_staff_preserves_channel_while_item_channel_and_silence_end_fiends_grip() {
    let (mut s, [bane, ally, foe]) = TestServer::arena([
        Seat::rad(HeroId::BANE)
            .level(6)
            .learn(AbilityId::FIENDS_GRIP, 1)
            .item(ItemId::METEOR_HAMMER),
        Seat::rad(HeroId::SVEN).east(-180).item(ItemId::FORCE_STAFF),
        Seat::dire(HeroId::PUDGE).east(350),
    ])
    .build();

    s.hero(bane)
        .cast_on(AbilityId::FIENDS_GRIP, foe)
        .until_cast();
    assert!(s.view(bane).is_channeling());
    s.expect_effect(foe, EffectId::BANE_FIENDS_GRIP);

    // Force Staff displaces channeling Bane without interrupting Fiend's Grip.
    let pos0 = s.view(bane).pos;
    s.hero(ally)
        .use_item_on(ItemId::FORCE_STAFF, bane)
        .until_cast();
    s.advance(500.ms());
    assert!(s.view(bane).is_channeling());
    assert!(dist(s.view(bane).pos, pos0) > 100.0);

    // Replacing Fiend's Grip with Meteor Hammer finishes Fiend's Grip cleanly.
    let bane_now = s.view(bane).pos;
    s.hero(bane)
        .use_item_on(ItemId::METEOR_HAMMER, bane_now)
        .until_cast();
    s.expect_status(bane, StatusFlags::CHANNELLING);
    s.expect_no_effect(foe, EffectId::BANE_FIENDS_GRIP);

    // Silence interrupts Fiend's Grip channel (7.42a).
    s.hero(bane).stop().refresh_hero(true, true).at(ARENA_WEST);
    s.hero(foe).at(arena_east(350));
    s.hero(bane)
        .cast_on(AbilityId::FIENDS_GRIP, foe)
        .until_cast();
    s.hero(foe).control(bane, ControlKind::Silence, 2.s());
    s.wait_for_channel_end(bane, 0.5.s());
}

#[test]
fn silence_during_relocate_delay_blocks_teleport_completion() {
    let (mut s, [io, enemy]) = TestServer::arena([
        Seat::rad(HeroId::WISP)
            .level(6)
            .learn(AbilityId::WISP_RELOCATE, 1),
        Seat::dire(HeroId::PUDGE).east(300),
    ])
    .build();
    let origin = s.view(io).pos;
    s.hero(io)
        .cast_on(AbilityId::WISP_RELOCATE, offset(origin, 1500, 0))
        .until_cast();
    s.hero(enemy).control(io, ControlKind::Silence, 5.s());
    s.advance(4.2.s());
    s.observe(io).pos.assert_eq(origin);
}

#[test]
fn astral_banish_preserves_gem_true_sight_and_radiance_aura() {
    let (mut s, [od, invis_foe]) = TestServer::arena([
        Seat::rad(HeroId::OBSIDIAN_DESTROYER)
            .level(6)
            .learn(AbilityId::ASTRAL_IMPRISONMENT, 4)
            .item(ItemId::GEM_OF_TRUE_SIGHT)
            .item("item_radiance"),
        Seat::dire(HeroId::RIKI)
            .east(220)
            .level(6)
            .learn(AbilityId::CLOAK_AND_DAGGER, 1),
    ])
    .with_fog()
    .build();

    s.wait_for_status(invis_foe, StatusFlags::INVISIBLE, 4.5.s());
    s.measure(od, |s| {
        s.hero(od)
            .cast_on(AbilityId::ASTRAL_IMPRISONMENT, od)
            .until_cast();
        s.expect_status(od, StatusFlags::OUT_OF_GAME);
        s.advance(1.2.s());
    })
    .damaged(invis_foe)
    .by_item("item_radiance")
    .assert_any();
    assert!(
        s.can_see(od, invis_foe),
        "banished OD carrying Gem must keep True Sight over invisible enemy"
    );
}

#[test]
fn kez_grappling_claw_tree_pull_aborts_if_tree_felled() {
    for fell_tree in [false, true] {
        let (mut s, [kez, chopper]) = TestServer::arena([
            Seat::rad(HeroId::KEZ)
                .level(7)
                .learn(AbilityId::GRAPPLING_CLAW, 4),
            Seat::dire(HeroId::PUDGE)
                .east(680)
                .item(ItemId::QUELLING_BLADE),
        ])
        .build();
        let tree_pos = arena_east(620);
        s.plant_tree(kez, tree_pos);
        s.hero(kez).face_toward(tree_pos);
        s.hero(chopper).face_toward(tree_pos);
        let start = s.view(kez).pos;
        s.hero(kez).cast_on(AbilityId::GRAPPLING_CLAW, tree_pos);
        if fell_tree {
            s.hero(chopper)
                .use_item_on(ItemId::QUELLING_BLADE, tree_pos)
                .until_cast();
        }
        s.advance(0.6.s());
        let moved = dist(s.view(kez).pos, start);
        if fell_tree {
            assert!(moved < 80.0, "felled tree prevents pull (moved={moved:.1})");
        } else {
            assert!(moved > 200.0, "standing tree pulls Kez (moved={moved:.1})");
        }
    }
}

#[test]
fn kez_grappling_claw_unit_pull_cancels_on_banish_and_supernova_lands_safely() {
    let (mut s, [kez, phoenix, foe]) = TestServer::arena([
        Seat::rad(HeroId::KEZ)
            .level(7)
            .learn(AbilityId::GRAPPLING_CLAW, 4),
        Seat::rad(HeroId::PHOENIX)
            .east(-180)
            .level(6)
            .learn(AbilityId::SUPERNOVA, 1)
            .scepter(),
        Seat::dire(HeroId::PUDGE)
            .east(550)
            .items([ItemId::MANTA, ItemId::FORCE_STAFF]),
    ])
    .passive()
    .build();

    s.hero(kez)
        .face_toward(foe)
        .cast_on(AbilityId::GRAPPLING_CLAW, foe);
    s.wait_forced_move_within(kez, 0.5.s());
    // Target pops Manta -> banish cancels Kez's unit pull immediately.
    s.hero(foe).use_item(ItemId::MANTA);
    s.wait_forced_move_end_within(kez, 0.5.s());

    // Allied Scepter Supernova on mid-pull Kez clears grapple and lands Kez on walkable ground.
    s.wait_for_status_end(foe, StatusFlags::OUT_OF_GAME, 0.5.s());
    for ill in s.illusions_of(foe) {
        s.hero(foe).destroy(ill);
    }
    s.hero(kez)
        .refresh_hero(true, true)
        .at(ARENA_WEST)
        .face_toward(foe)
        .cast_on(AbilityId::GRAPPLING_CLAW, foe);
    s.wait_forced_move_within(kez, 0.5.s());
    let egg = s.view(phoenix).pos;
    s.hero(phoenix)
        .cast_on(AbilityId::SUPERNOVA, kez)
        .until_cast();
    s.expect_status(kez, StatusFlags::OUT_OF_GAME);
    s.wait_for_status_end(kez, StatusFlags::OUT_OF_GAME, 8.s());
    let landed = s.view(kez).pos;
    // Phoenix emerges at the egg and Kez lands in clear space beside Phoenix (~58u Ring 2).
    s.observe(kez).pos.assert_within(
        egg,
        dotaoss_testkit::Interval::data(
            "Kez lands in FindClearSpaceForUnit ring 2 (~58u) beside Phoenix",
            Fixed::ZERO..=Fixed::from_int(59),
        ),
    );
    s.observe(kez)
        .pos
        .assert_outside(egg, s.view(kez).collision + s.view(phoenix).collision);
    s.hero(kez).move_to(ARENA_WEST);
    s.advance(1.s());
    assert!(
        dist(s.view(kez).pos, landed) > 100.0,
        "Kez must land on walkable ground and move freely after Supernova"
    );
}

#[test]
fn lotus_reflected_finger_triggers_caster_linkens_sphere() {
    let (mut s, [lion, sven]) = TestServer::arena([
        Seat::rad(HeroId::LION)
            .level(6)
            .learn(AbilityId::FINGER_OF_DEATH, 1)
            .item("item_sphere")
            .refresh(),
        Seat::dire(HeroId::SVEN)
            .at(ARENA_EAST)
            .item("item_lotus_orb")
            .refresh(),
    ])
    .build();
    s.hero(sven)
        .use_item_on("item_lotus_orb", sven)
        .until_cast();
    let lion_hp0 = s.view(lion).hp;
    s.hero(lion).cast_on(AbilityId::FINGER_OF_DEATH, sven);
    s.advance(1.s());
    assert!(
        s.view(lion).hp >= lion_hp0,
        "Lotus-reflected Finger blocked by Lion's Linken's Sphere"
    );
}

#[test]
fn banish_ignores_status_resistance_and_keeps_full_duration() {
    let (mut s, [od, sb]) = TestServer::arena([
        Seat::rad(HeroId::OBSIDIAN_DESTROYER)
            .level(7)
            .learn(AbilityId::ASTRAL_IMPRISONMENT, 4)
            .refresh(),
        Seat::dire(HeroId::SPIRIT_BREAKER)
            .at(ARENA_EAST)
            .level(7)
            .learn(AbilityId::BULLDOZE, 4)
            .refresh(),
    ])
    .facing_each_other()
    .build();
    s.hero(sb).cast(AbilityId::BULLDOZE).until_cast();
    assert_eq!(s.view(sb).status_resist, Fixed::from_ratio(70, 100));
    s.hero(od)
        .cast_on(AbilityId::ASTRAL_IMPRISONMENT, sb)
        .until_effect(sb, EffectId::ASTRAL_IMPRISONMENT_PRISON);
    let astral_left = s
        .view(sb)
        .effect_remaining(EffectId::ASTRAL_IMPRISONMENT_PRISON)
        .unwrap();
    // Full 4.0s (with 70% SR bug it would shrink to ~1.2s).
    assert!(
        astral_left >= 3.65.s(),
        "Banish must ignore 70% SR (got {astral_left:?} left)"
    );
}

#[test]
fn stun_interrupting_cast_point_preserves_queued_burrowstrike() {
    let (mut s, [sk, _axe]) = TestServer::arena([
        Seat::rad(HeroId::SAND_KING)
            .level(6)
            .skills(&[(AbilityId::EPICENTER, 1), (AbilityId::BURROWSTRIKE, 1)]),
        Seat::dire(HeroId::AXE).east(600),
    ])
    .build();
    let epi_slot = s.view(sk).ability_slot(AbilityId::EPICENTER);
    let bur_slot = s.view(sk).ability_slot(AbilityId::BURROWSTRIKE);
    s.step_issued(
        sk,
        &[IssuedOrder::hero(Order::Cast {
            slot: epi_slot,
            target: Target::None,
        })],
    );
    assert!(s.view(sk).is_casting());
    let target_pos = offset(s.view(sk).pos, 300, 0);
    s.step_issued(
        sk,
        &[IssuedOrder::hero(Order::Cast {
            slot: bur_slot,
            target: Target::Pos(target_pos),
        })
        .queued()],
    );
    assert_eq!(s.view(sk).queue().len(), 1);
    s.hero(sk).stun_self(1.s());
    s.advance(150.ms());
    s.expect_status(sk, StatusFlags::STUNNED);
    assert!(!s.view(sk).is_casting());
    assert_eq!(s.view(sk).queue().len(), 1, "Burrowstrike stays queued");
    s.wait_until(4.5.s(), "queued Burrowstrike casts after stun ends", |s| {
        !s.view(sk).ability_ready(AbilityId::BURROWSTRIKE)
    });
}

#[test]
fn equal_distance_target_ties_vary_by_match_seed_not_slot_index() {
    let axe_pos = Vec2::from_ints(8400, 8400);
    let (mut sven_picks, mut lion_picks) = (0usize, 0usize);
    for seed in 1u8..=24 {
        let (mut s, [luna, axe, sven, lion]) = TestServer::arena([
            Seat::rad(HeroId::LUNA)
                .at(offset(axe_pos, -220, 0))
                .level(8)
                .learn(AbilityId::MOON_GLAIVE, 1),
            Seat::dire(HeroId::AXE).at(axe_pos),
            Seat::dire(HeroId::SVEN).at(offset(axe_pos, 0, 150)),
            Seat::dire(HeroId::LION).at(offset(axe_pos, 0, -150)),
        ])
        .master_key([seed; 32])
        .build();
        for seat in [axe, sven, lion] {
            s.hero(seat).root_self(10.s()).disarm_self(10.s());
        }
        s.hero(luna).at(offset(axe_pos, -220, 0));
        s.hero(axe).at(axe_pos);
        s.hero(sven).at(offset(axe_pos, 0, 150));
        s.hero(lion).at(offset(axe_pos, 0, -150));
        assert_eq!(
            s.view(sven).pos.distance_squared(s.view(axe).pos),
            s.view(lion).pos.distance_squared(s.view(axe).pos)
        );
        let (sven_id, lion_id) = (
            s.entity_of(luna, sven).unwrap(),
            s.entity_of(luna, lion).unwrap(),
        );
        let mark = s.checkpoint();
        s.hero(luna).attack(axe);
        let find_first = |s: &TestServer| {
            s.events_for(luna)
                .since(mark)
                .damaged_any()
                .by_ability(AbilityId::MOON_GLAIVE)
                .iter()
                .find_map(|e| match e.kind {
                    EventKind::Damaged { target, .. } if target == sven_id || target == lion_id => {
                        Some(target)
                    }
                    _ => None,
                })
        };
        s.wait_until(2.s(), "first Moon Glaive bounce", |s| {
            find_first(s).is_some()
        });
        if find_first(&s) == Some(sven_id) {
            sven_picks += 1;
        } else {
            lion_picks += 1;
        }
    }
    assert!(
        sven_picks > 0 && lion_picks > 0,
        "ties must vary by seed: sven={sven_picks}, lion={lion_picks}"
    );
}

#[test]
fn silence_interrupts_channeled_hero_ability() {
    let (mut s, [enigma, silencer]) = TestServer::arena([
        Seat::rad(HeroId::ENIGMA)
            .level(6)
            .learn(AbilityId::BLACK_HOLE, 1),
        Seat::dire(HeroId::SILENCER)
            .east(800)
            .level(6)
            .learn(AbilityId::GLOBAL_SILENCE, 1),
    ])
    .passive()
    .build();

    s.hero(enigma)
        .cast_on(AbilityId::BLACK_HOLE, arena_east(150))
        .until_cast();
    s.wait_for_status(enigma, StatusFlags::CHANNELLING, 1.s());
    s.hero(silencer)
        .cast(AbilityId::GLOBAL_SILENCE)
        .until_effect(enigma, EffectId::GLOBAL_SILENCE);
    s.wait_for_channel_end(enigma, 0.5.s());
}

#[test]
fn stationary_unit_targeted_channel_keeps_turning_toward_target() {
    let (mut s, [pugna, bat]) = TestServer::arena([
        Seat::rad(HeroId::PUGNA)
            .level(6)
            .learn(AbilityId::LIFE_DRAIN, 1),
        Seat::dire(HeroId::BATRIDER)
            .east(400)
            .level(7)
            .learn(AbilityId::STICKY_NAPALM, 4),
    ])
    .passive()
    .build();

    let pugna_pos = s.view(pugna).pos;
    s.hero(bat)
        .cast_on(AbilityId::STICKY_NAPALM, pugna_pos)
        .until_cast();
    s.advance(0.5.s());
    s.hero(pugna)
        .face_toward(arena_east(-400))
        .cast_on(AbilityId::LIFE_DRAIN, bat)
        .until_cast();
    s.wait_for_status(pugna, StatusFlags::CHANNELLING, 1.5.s());

    s.hero(bat).move_to(arena_offset(0, 400));
    let facing_at_start = s.view(pugna).facing;
    s.advance(1.s());
    let facing_later = s.view(pugna).facing;
    let gap = facing_gap(
        facing_later,
        facing_towards(s.view(pugna).pos, s.view(bat).pos),
    );
    assert!(
        facing_later != facing_at_start && gap < 1_000,
        "Life Drain must track moving target (start={facing_at_start:?}, later={facing_later:?}, gap={gap})"
    );
}

#[test]
fn unit_targeted_channel_finishes_turning_toward_target() {
    const MID_OPEN: Vec2 = Vec2::from_ints(9000, 9000);
    let (mut s, [bane, axe]) = TestServer::arena([
        Seat::rad(HeroId::BANE)
            .at(MID_OPEN)
            .level(6)
            .learn(AbilityId::FIENDS_GRIP, 1),
        Seat::dire(HeroId::AXE).at(offset(MID_OPEN, -250, 0)).held(),
    ])
    .build();
    s.hero(bane).move_to(offset(MID_OPEN, 200, 0));
    s.advance(350.ms());
    s.hero(bane).stop();

    let west = facing_towards(s.view(bane).pos, s.view(axe).pos);
    assert!(facing_gap(s.view(bane).facing, west) > 25_000);
    s.hero(bane)
        .cast_on(AbilityId::FIENDS_GRIP, axe)
        .until_effect(axe, EffectId::BANE_FIENDS_GRIP);
    s.advance(1.5.s());
    s.expect_effect(axe, EffectId::BANE_FIENDS_GRIP);
    assert!(
        facing_gap(s.view(bane).facing, west) < 1_000,
        "unit-targeted channel finishes turning to face target"
    );

    let north_pos = offset(s.view(bane).pos, 0, 250);
    s.hero(axe).at(north_pos);
    s.advance(700.ms());
    s.expect_effect(axe, EffectId::BANE_FIENDS_GRIP);
    let north = facing_towards(s.view(bane).pos, s.view(axe).pos);
    assert!(
        facing_gap(s.view(bane).facing, north) < 1_000,
        "unit-targeted channel keeps turning mid-channel"
    );
}

/// Catalog case DotaOSS already matches: it passes in DotaOSS and in live Dota 7.42a (build 6997).
///
/// Casting a `Behavior::DONT_RESUME_ATTACK` spell (Terrorblade Sunder) must not chase the target.
///
/// - Dota `7.42a`: After casting Sunder on an enemy, Terrorblade stays at his cast position
///   `(8000, 5000)`.
/// - `DotaOSS`: `Order::Cast` ignores `Behavior::DONT_RESUME_ATTACK`, causing Terrorblade to walk
///   toward Axe (~146 units east to `(8146, 5024)`).
/// - Root cause: `crates/dotaoss_server/src/game/match_world.rs:780-786` (compare `Order::Use` at `match_world.rs:705`).
/// - Bug class: Order state transition / Behavior::DONT_RESUME_ATTACK.
#[test]
fn cast_ignores_dont_resume_attack_behavior_flag() {
    use dotaoss_scenarios::helpers::ab_key as ab;
    use dotaoss_scenarios::helpers::hero_key as hero;
    use dotaoss_testkit::ARENA_WEST;
    use dotaoss_testkit::DurationExt;
    use dotaoss_testkit::Seat;
    use dotaoss_testkit::TestServer;

    let (mut s, [tb, axe]) = TestServer::arena([
        Seat::rad(hero("npc_dota_hero_terrorblade"))
            .at(ARENA_WEST)
            .level(18)
            .learn(ab("terrorblade_sunder"), 3)
            .disarmed(),
        Seat::dire(hero("npc_dota_hero_axe"))
            .east(350)
            .level(18)
            .disarmed(),
    ])
    .passive()
    .build();

    s.hero(tb).set_vitals(Some(400), None);
    s.advance(0.2.s());
    s.hero(tb).cast_on(ab("terrorblade_sunder"), axe);
    s.advance(1.0.s());

    s.observe(tb).pos.assert_eq(ARENA_WEST);
}

#[test]
#[ignore = "pv3 RED: a silence in the swing of an orb cast by hand stops the whole attack"]
fn silence_in_the_swing_of_liquid_fire_leaves_a_plain_attack() {
    let (mut s, [jakiro, lion]) = TestServer::arena([
        Seat::rad(HeroId::JAKIRO)
            .level(25)
            .learn(AbilityId::LIQUID_FIRE, 4),
        Seat::dire(HeroId::LION)
            .east(400)
            .level(25)
            .item(ItemId::HEART),
    ])
    .facing_each_other()
    .passive()
    .build();
    s.advance(200.ms());
    let mark = s.checkpoint();
    s.hero(jakiro).cast_on(AbilityId::LIQUID_FIRE, lion);
    s.advance(166.ms());
    s.hero(jakiro)
        .control(Target::None, ControlKind::Silence, 3.s());
    s.advance(1.5.s());
    s.observe(lion)
        .has_effect(EffectId::LIQUID_FIRE_BURN)
        .assert_false();
    s.observe_damage_since(mark, lion).by_attack().assert_gt(0);
}
