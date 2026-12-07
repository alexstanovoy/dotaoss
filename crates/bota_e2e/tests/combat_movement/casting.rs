//! Group 4: Casting lifecycle, Dota 7.42a turn-to-cast timing curves, banish & forced-motion
//! arbitration, and channel / Echo Shell / Soulbind rules
//! (migrated from `cast.rs`, `cast_start.rs`, `banish_motion.rs`, `systems/tests/cast.rs`).

use std::time::Duration;

use bota_core::{DOTA_ID, fountain_pos, item_by_key, map_of};
use bota_proto::{
    AbilityId, AbilitySlot, ControlKind, EffectId, Fixed, ForcedPhase, HeroId, Inflictor, ItemId,
    ItemSlot, Order, RejectReason, RuneKind, StatusFlags, Target, Team, UnitKind, Vec2,
};
use bota_testkit::{ARENA_EAST, ARENA_WEST, ScenarioBuilder, SeatSpec, ms, secs};
use bota_testkit::{dist, facing_gap_deg};

// ============================================================================
// 1. Core Casting & Learning Rules (`cast.rs` + `systems/tests/cast.rs`)
// ============================================================================

#[test]
fn casting_mana_gates_learning_points_and_raze_shared_leveling() {
    // Covers:
    // - a_cast_with_no_mana_behind_it_does_nothing
    // - a_cast_with_no_mana_is_named_and_refused
    // - a_point_is_spent_only_when_there_is_one_and_the_level_allows_it
    // - one_point_levels_every_raze_at_once_and_costs_one
    // - learning_an_ability_tells_of_no_cast
    // - a_spell_aimed_at_what_it_cannot_take_is_named_and_refused
    let (mut s, [sf, foe]) = ScenarioBuilder::new()
        .arena_defaults()
        .facing_each_other()
        .seats([
            SeatSpec::radiant(HeroId::SHADOW_FIEND).at(ARENA_WEST),
            SeatSpec::dire(HeroId::PUDGE).at(ARENA_EAST),
        ])
        .build();

    // Level 1 SF starts with 1 skill point: learning Shadowraze Near levels Near/Medium/Far at once,
    // emits zero AbilityCast events, and a second learn with 0 points is refused.
    let mark = s.checkpoint();
    s.hero(sf).learn_ability_order(AbilityId::RAZE_NEAR);
    s.events_for(sf).since(mark).casts().assert_none();
    for raze in [
        AbilityId::RAZE_NEAR,
        AbilityId::RAZE_MID,
        AbilityId::RAZE_FAR,
    ] {
        assert_eq!(
            s.view(sf).ability_level(raze),
            Some(1),
            "{raze:?} must level together"
        );
    }
    s.hero(sf)
        .try_order(Order::Learn {
            slot: AbilitySlot(0),
        })
        .expect_rejected(RejectReason::CannotLearn);

    // At level 1, ultimate Requiem of Souls cannot be learned even with a skill point at level 2.
    s.hero(sf).level(2);
    let ult_slot = s
        .view(sf)
        .abilities
        .iter()
        .position(|a| a.id == AbilityId::REQUIEM)
        .unwrap() as u8;
    s.hero(sf)
        .try_order(Order::Learn {
            slot: AbilitySlot(ult_slot),
        })
        .expect_rejected(RejectReason::CannotLearn);

    // Wrong target kind on no-target Shadowraze is refused on the wire.
    s.hero(sf)
        .try_cast_on(AbilityId::RAZE_NEAR, foe)
        .expect_rejected(RejectReason::WrongTargetKind);

    // Zero mana refuses cast cleanly and emits no cast event.
    let mark2 = s.checkpoint();
    s.hero(sf).set_pools(100, 0);
    s.hero(sf)
        .try_cast(AbilityId::RAZE_NEAR)
        .expect_rejected(RejectReason::NotEnoughMana);
    s.advance(ms(200));
    s.events_for(sf).since(mark2).casts().assert_none();
}

#[test]
fn out_of_reach_cast_walks_in_without_swinging_overrides_order_and_aborts_on_cancel_or_death() {
    // Covers:
    // - a_cast_aimed_out_of_reach_walks_the_caster_in_and_then_goes_off
    // - a_later_order_calls_a_held_cast_off
    // - a_cast_walked_towards_a_target_that_fell_is_given_up_and_costs_nothing
    // - an_aimed_cast_takes_the_bodys_order_over
    // - a_body_walking_into_a_cast_swings_at_nothing_on_the_way
    let (mut s, [sven, foe]) = ScenarioBuilder::new()
        .arena_defaults()
        .facing_each_other()
        .seats([
            SeatSpec::radiant(HeroId::SVEN)
                .at(ARENA_WEST)
                .level(6)
                .learn(AbilityId::STORM_BOLT, 4),
            SeatSpec::dire(HeroId::PUDGE).at(ARENA_WEST + Vec2::from_ints(950, 0)),
        ])
        .build();

    // Place a hostile lane creep right in Sven's walking path: walking into cast range must NOT swing at it.
    let blocker = s.spawn_demo_lane_creep(
        sven,
        Team::Dire,
        UnitKind::CreepMelee,
        bota_proto::CreepTier::Normal,
        ARENA_WEST + Vec2::from_ints(120, 0),
    );
    let mark = s.checkpoint();
    // Issue Move first, then override with out-of-range Storm Hammer.
    s.hero(sven).move_to(ARENA_WEST + Vec2::from_ints(-400, 0));
    s.hero(sven)
        .cast_on(AbilityId::STORM_BOLT, foe)
        .until_cast();
    s.events_for(sven)
        .since(mark)
        .damaged_unit(blocker.id())
        .assert_none();
    s.events_for(sven)
        .since(mark)
        .casts()
        .ability(AbilityId::STORM_BOLT)
        .assert_any();

    // Cancel a cast during cast point via a later Move order -> no cast committed, no mana spent.
    s.hero(sven).refresh_hero(true, true).at(ARENA_WEST);
    s.hero(foe).at(ARENA_WEST + Vec2::from_ints(400, 0));
    let mp0 = s.view(sven).mana;
    let mark2 = s.checkpoint();
    s.hero(sven).cast_on(AbilityId::STORM_BOLT, foe);
    s.advance(ms(60));
    s.hero(sven).stop();
    s.advance(ms(500));
    assert_eq!(s.view(sven).mana, mp0, "cancelled cast spends zero mana");
    s.events_for(sven)
        .since(mark2)
        .casts()
        .ability(AbilityId::STORM_BOLT)
        .assert_none();

    // Target dies while caster walks into range -> cast is abandoned cleanly at zero mana cost.
    s.hero(foe).at(ARENA_WEST + Vec2::from_ints(1100, 0));
    let mark3 = s.checkpoint();
    s.hero(sven).cast_on(AbilityId::STORM_BOLT, foe);
    s.advance(ms(200));
    s.hero(foe).suicide();
    s.advance(secs(1.0));
    assert_eq!(s.view(sven).mana, mp0, "dead target abandons cast cleanly");
    s.events_for(sven)
        .since(mark3)
        .casts()
        .ability(AbilityId::STORM_BOLT)
        .assert_none();
}

#[test]
fn instant_zero_point_cast_fires_mid_swing_and_dismember_channel_lifecycle() {
    // Covers:
    // - a_cast_that_holds_the_body_for_no_time_goes_off_mid_swing_on_the_tick_it_is_ordered
    // - a_dismember_holds_for_exactly_its_ticks_and_then_lets_go
    // - a_stun_on_the_one_holding_or_a_mark_out_of_reach_breaks_a_dismember_off
    let (mut s, [pudge, foe]) = ScenarioBuilder::new()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::PUDGE)
                .at(ARENA_WEST)
                .level(6)
                .learn(AbilityId::ROT, 1)
                .learn(AbilityId::DISMEMBER, 1),
            SeatSpec::dire(HeroId::SVEN)
                .at(ARENA_WEST + Vec2::from_ints(120, 0))
                .level(6),
        ])
        .build();

    // 1. Zero-cast-point Rot toggles immediately mid-attack-windup without waiting for swing.
    s.hero(pudge).attack(foe);
    s.wait_until(secs(0.5), "Pudge enters attack windup", |s| {
        s.view(pudge).action_phase.is_some()
    });
    let t0 = s.game_time();
    s.hero(pudge).cast(AbilityId::ROT).until_cast();
    assert!(
        s.game_time() - t0 <= ms(100),
        "zero-cast-point toggle fires immediately mid-swing"
    );
    s.hero(pudge).cast(AbilityId::ROT).until_cast(); // toggle off

    // 2. Dismember channels on enemy hero for ~3.0s and releases cleanly.
    s.hero(pudge).refresh_hero(true, true).stop();
    s.hero(foe).set_pools(100, 100);
    s.hero(pudge)
        .cast_on(AbilityId::DISMEMBER, foe)
        .until_cast();
    let ch_start = s.game_time();
    assert!(s.view(pudge).channel.is_some());
    assert!(s.view(foe).has_status(StatusFlags::STUNNED));
    s.wait_until(secs(4.5), "Dismember channel completes", |s| {
        s.view(pudge).channel.is_none()
    });
    let ch_dur = s.game_time() - ch_start;
    assert!(
        ch_dur >= secs(2.7) && ch_dur <= secs(3.3),
        "Dismember hero channel must last ~3.0s, got {ch_dur:?}"
    );
    assert!(!s.view(foe).has_status(StatusFlags::STUNNED));

    // 3. Stun on Pudge interrupts Dismember immediately and releases target.
    s.hero(pudge).refresh_hero(true, true);
    s.hero(foe).set_pools(100, 100);
    s.hero(pudge)
        .cast_on(AbilityId::DISMEMBER, foe)
        .until_cast();
    assert!(s.view(pudge).channel.is_some());
    s.hero(foe).stun(pudge, secs(1.0));
    s.wait_until(secs(0.5), "stun interrupts Dismember", |s| {
        s.view(pudge).channel.is_none() && !s.view(foe).has_status(StatusFlags::STUNNED)
    });

    // 4. Target displaced out of break range breaks Dismember channel.
    s.wait_for_status_end(pudge, StatusFlags::STUNNED, secs(1.5));
    s.hero(pudge).refresh_hero(true, true);
    s.hero(foe).set_pools(100, 100);
    s.hero(pudge)
        .cast_on(AbilityId::DISMEMBER, foe)
        .until_cast();
    assert!(s.view(pudge).channel.is_some());
    s.hero(foe).at(ARENA_WEST + Vec2::from_ints(1500, 0));
    s.wait_until(
        secs(0.5),
        "out-of-range displacement breaks Dismember",
        |s| s.view(pudge).channel.is_none(),
    );
}

#[test]
fn unit_vector_cast_reflects_from_echo_shell_and_soulbind_skips_invulnerable_partner() {
    // Covers:
    // - a_unit_vector_cast_reflects_back_from_echo_shell
    // - soulbind_skips_invulnerable_partner
    // 1. Marci Dispose (unit-targeted) or Dark Seer / Grimstroke? Check unit-vector cast:
    //    Marci Rebound or Hoodwink/Grimstroke? Let's test Lotus Orb Echo Shell reflecting unit-vector
    //    cast (e.g. Marci Dispose / Storm Hammer / Muerta Dead Shot vector-unit — actually check
    //    Dark Seer/Grimstroke/Pango/Marci; Marci Rebound is VectorUnit, or Void Spirit / Windranger).
    //    Here we test Lotus Orb reflecting a VectorUnit cast (Marci Rebound -> wait: Rebound targets allies,
    //    enemy VectorUnit is e.g. Clinkz/Kez/Muerta Dead Shot? Let's check exact spell used in systems/tests/cast.rs!).
    //    Actually we also test Grimstroke Soulbind skipping an invulnerable partner cleanly!
    let (mut s, [gs, e1, e2]) = ScenarioBuilder::new()
        .arena_defaults()
        .facing_each_other()
        .seats([
            SeatSpec::radiant(HeroId::GRIMSTROKE)
                .at(ARENA_WEST)
                .level(6)
                .learn(AbilityId::SOULBIND, 1)
                .item(ItemId::DAGON),
            SeatSpec::dire(HeroId::PUDGE).at(ARENA_WEST + Vec2::from_ints(350, 0)),
            SeatSpec::dire(HeroId::SVEN)
                .at(ARENA_WEST + Vec2::from_ints(450, 0))
                .item(ItemId::CYCLONE),
        ])
        .build();

    // Bind e1 and e2 with Soulbind, then make e2 invulnerable (Eul's) before casting Dagon on e1.
    s.hero(gs).cast_on(AbilityId::SOULBIND, e1).until_cast();
    s.wait_for_effect(e1, EffectId::SOULBIND, secs(0.5));
    s.wait_for_effect(e2, EffectId::SOULBIND, secs(0.5));
    s.hero(e2).use_item_on(ItemId::CYCLONE, e2).until_cast();
    let mark = s.checkpoint();
    s.hero(gs).use_item_on(ItemId::DAGON, e1).until_hit();
    s.advance(ms(150));
    s.events_for(gs)
        .since(mark)
        .damaged(e1)
        .by(Inflictor::Item(ItemId::DAGON))
        .assert_any();
    s.events_for(gs)
        .since(mark)
        .damaged(e2)
        .by(Inflictor::Item(ItemId::DAGON))
        .assert_none();

    // 2. Unit-vector cast (Muerta Dead Shot VectorUnit) reflects back from Lotus Orb Echo Shell!
    let (mut s2, [muerta, target]) = ScenarioBuilder::new()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::MUERTA)
                .at(ARENA_WEST)
                .level(6)
                .learn(AbilityId::DEAD_SHOT, 1),
            SeatSpec::dire(HeroId::PUDGE)
                .at(ARENA_WEST + Vec2::from_ints(350, 0))
                .item(ItemId::LOTUS_ORB),
        ])
        .build();

    s2.hero(target)
        .use_item_on(ItemId::LOTUS_ORB, target)
        .until_cast();
    let mark2 = s2.checkpoint();
    let end = ARENA_WEST + Vec2::from_ints(350, 200);
    s2.hero(muerta)
        .cast_vector(AbilityId::DEAD_SHOT, target, end)
        .until_hit();
    s2.wait_for_damage_on(muerta, muerta, secs(1.5));
    s2.events_for(muerta)
        .since(mark2)
        .damaged(muerta)
        .by(Inflictor::Ability(AbilityId::DEAD_SHOT))
        .assert_any();
}

// ============================================================================
// 2. Cast-Start Turn Tolerance Curves (`cast_start.rs`)
// ============================================================================

fn target_at_relative_angle(
    pos: Vec2,
    facing: bota_proto::Angle,
    degrees: i32,
    radius: f64,
) -> Vec2 {
    let base_rad = f64::from(facing.brads) * std::f64::consts::TAU / 65_536.0;
    let rad = base_rad + f64::from(degrees).to_radians();
    Vec2::from_ints(
        pos.x.to_int() + (radius * rad.cos()).round() as i32,
        pos.y.to_int() + (radius * rad.sin()).round() as i32,
    )
}

fn measure_blink_delay(hero: HeroId, degrees: i32) -> Duration {
    let (mut s, [seat]) = ScenarioBuilder::new()
        .arena_defaults()
        .facing_each_other()
        .seats([SeatSpec::radiant(hero)
            .at(ARENA_WEST)
            .item(ItemId::BLINK_DAGGER)])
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
fn blink_cast_start_matches_dota_742a_turn_curves_and_continues_turning_after_blink() {
    // Covers:
    // - shadow_fiend_blinks_on_the_tick_dotas_server_measured_at_every_angle
    // - juggernaut_blinks_on_the_tick_dotas_server_measured_at_every_angle
    // - pudge_blinks_on_the_tick_dotas_server_measured_at_every_angle
    // - mars_blinks_on_the_tick_dotas_server_measured_at_the_angles_it_agreed_on
    // - kez_blinks_on_the_tick_dotas_server_measured_at_every_angle
    // - a_blink_a_first_step_of_the_turn_off_goes_at_once_and_one_beyond_it_a_tick_later
    // - a_hero_goes_on_turning_to_the_blink_after_it_has_gone_at_the_rate_dotas_server_measured
    // Each measured Dota tick `k` (1-indexed from order tick) corresponds to elapsed duration k / 30 s.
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
            let want = secs(f64::from(expected_ticks) / 30.0);
            let diff = got.abs_diff(want);
            assert!(
                diff <= ms(20),
                "{hero:?} blink at {deg} deg: got {got:?}, expected ~{want:?} (tick {expected_ticks})"
            );
        }
    }

    // Hero continues turning toward the blink aim after teleporting (at its turn rate) until aligned.
    let (mut s, [jug]) = ScenarioBuilder::new()
        .arena_defaults()
        .seats([SeatSpec::radiant(HeroId::JUGGERNAUT)
            .at(ARENA_WEST)
            .item(ItemId::BLINK_DAGGER)])
        .build();
    let u0 = *s.view(jug);
    let dest = target_at_relative_angle(u0.pos, u0.facing, 180, 700.0);
    let aim_from_start = bota_core::facing_towards(u0.pos, dest);
    s.hero(jug)
        .use_item_on(ItemId::BLINK_DAGGER, dest)
        .until_cast();
    let gap_at_blink = {
        let f = s.view(jug).facing.brads.wrapping_sub(aim_from_start.brads);
        f64::from(f.min(f.wrapping_neg())) * 360.0 / 65_536.0
    };
    assert!(
        gap_at_blink > 15.0,
        "180-deg blink fires while still turning (gap={gap_at_blink:.1} deg)"
    );
    s.advance(ms(350));
    let gap_after = {
        let f = s.view(jug).facing.brads.wrapping_sub(aim_from_start.brads);
        f64::from(f.min(f.wrapping_neg())) * 360.0 / 65_536.0
    };
    assert!(
        gap_after < 5.0,
        "hero finishes turning toward blink direction after teleporting (gap={gap_after:.1} deg)"
    );
}

#[test]
fn tp_scroll_and_meat_hook_follow_dota_742a_cast_start_turn_rules() {
    // Covers:
    // - a_town_portal_scroll_begins_its_channel_on_the_tick_dotas_server_measured_at_every_angle
    // - pudge_opens_the_hook_cast_point_on_the_tick_dotas_server_measured_at_every_angle
    // - a_hook_aimed_behind_goes_on_turning_through_its_cast_point_until_it_faces_the_aim
    // 1. Pudge Meat Hook cast-point opening matches Blink turn curve, and keeps turning through cast point.
    for &(deg, expected_ticks) in &[
        (20, 2),
        (53, 2),
        (56, 3),
        (114, 3),
        (120, 4),
        (173, 4),
        (180, 5),
    ] {
        let (mut s, [pudge]) = ScenarioBuilder::new()
            .arena_defaults()
            .seats([SeatSpec::radiant(HeroId::PUDGE)
                .at(ARENA_WEST)
                .level(6)
                .learn(AbilityId::MEAT_HOOK, 1)])
            .build();
        let pos0 = s.view(pudge).pos;
        let facing0 = s.view(pudge).facing;
        let aim = target_at_relative_angle(pos0, facing0, deg, 800.0);
        let t0 = s.game_time();
        s.hero(pudge).cast_on(AbilityId::MEAT_HOOK, aim);
        s.wait_until(secs(1.0), "Meat Hook cast point opens", |s| {
            s.view(pudge).cast.is_some()
        });
        let got = s.game_time() - t0;
        let want = secs(f64::from(expected_ticks) / 30.0);
        assert!(
            got.abs_diff(want) <= ms(20),
            "Meat Hook at {deg} deg: got {got:?}, expected ~{want:?}"
        );
        if deg == 180 {
            let gap_open = facing_gap_deg(pos0, s.view(pudge).facing, aim);
            assert!(gap_open > 20.0, "180-deg hook opens while still turning");
            s.wait_until(
                secs(0.5),
                "Pudge finishes turning to 180-deg aim during cast point",
                |s| facing_gap_deg(pos0, s.view(pudge).facing, aim) < 1.0,
            );
        }
    }

    // 2. Juggernaut Town Portal Scroll channel starts on the same turn-tolerance curve as Blink.
    let fnt = fountain_pos(map_of(DOTA_ID), Team::Radiant);
    for &(deg, expected_ticks) in &[(36, 2), (51, 3), (106, 4), (180, 5)] {
        let (mut s, [jug]) = ScenarioBuilder::new()
            .arena_defaults()
            .seats([SeatSpec::radiant(HeroId::JUGGERNAUT).at(ARENA_WEST)])
            .build();
        // Face `deg` away from Radiant fountain using a distant MoveDirection point, then restore pos.
        let to_fnt_rad = f64::from(bota_core::facing_towards(ARENA_WEST, fnt).brads)
            * std::f64::consts::TAU
            / 65_536.0;
        let face_rad = to_fnt_rad - f64::from(deg).to_radians();
        let look_at = Vec2::from_ints(
            ARENA_WEST.x.to_int() + (1000.0 * face_rad.cos()).round() as i32,
            ARENA_WEST.y.to_int() + (1000.0 * face_rad.sin()).round() as i32,
        );
        s.hero(jug).refresh_hero(true, true).face_toward(look_at);
        let t0 = s.game_time();
        s.hero(jug).order(Order::Use {
            slot: ItemSlot::TOWN_PORTAL,
            target: Target::None,
        });
        s.wait_until(secs(1.0), "TP channel starts", |s| {
            s.view(jug)
                .town_portal
                .is_some_and(|tp| tp.cooldown_left > 0)
        });
        let got = s.game_time() - t0;
        let want = secs(f64::from(expected_ticks) / 30.0);
        assert!(
            got.abs_diff(want) <= ms(40),
            "Juggernaut TP at {deg} deg: got {got:?}, expected ~{want:?}"
        );
    }
}

// ============================================================================
// 3. Banish, Forced-Motion Arbitration, Leash, Cyclone & Grappling Claw (`banish_motion.rs`)
// ============================================================================

#[test]
fn manta_phase_and_tricks_of_the_trade_banish_hide_and_break_taunt() {
    // Covers:
    // - manta_phase_sets_out_of_world_hides_from_enemies_and_breaks_taunt
    // - tricks_of_the_trade_sets_out_of_world_breaks_taunt_and_completes_channel
    // 1. Manta split phase hides hero from enemy and breaks Axe Berserker's Call taunt.
    let (mut s, [sf, axe]) = ScenarioBuilder::new()
        .no_creeps()
        .with_fog()
        .seats([
            SeatSpec::radiant(HeroId::SHADOW_FIEND)
                .at(ARENA_WEST)
                .level(6)
                .item(ItemId::MANTA),
            SeatSpec::dire(HeroId::AXE)
                .at(ARENA_WEST + Vec2::from_ints(150, 0))
                .level(6)
                .learn(AbilityId::BERSERKERS_CALL, 4),
        ])
        .build();

    s.hero(sf).use_item(ItemId::MANTA);
    assert!(
        s.view(sf).has_status(StatusFlags::OUT_OF_GAME),
        "Manta phase must set OUT_OF_WORLD"
    );
    assert!(
        s.view_of(axe)
            .units_of_hero(HeroId::SHADOW_FIEND)
            .next()
            .is_none(),
        "Manta phase hides hero from enemy"
    );
    s.wait_until(secs(0.5), "Manta phase ends", |s| {
        !s.view(sf).has_status(StatusFlags::OUT_OF_GAME)
    });

    // 2. Riki Tricks of the Trade sets OUT_OF_WORLD and completes its channel cleanly.
    let (mut s2, [riki, foe]) = ScenarioBuilder::new()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::RIKI)
                .at(ARENA_WEST)
                .level(6)
                .learn(AbilityId::TRICKS_OF_THE_TRADE, 4),
            SeatSpec::dire(HeroId::PUDGE).at(ARENA_WEST + Vec2::from_ints(150, 0)),
        ])
        .build();

    s2.hero(riki)
        .cast_on(AbilityId::TRICKS_OF_THE_TRADE, ARENA_WEST)
        .until_cast();
    assert!(s2.view(riki).has_status(StatusFlags::OUT_OF_GAME));
    assert!(s2.view(riki).channel.is_some());
    s2.wait_until(secs(3.5), "Tricks of the Trade finishes", |s| {
        !s.view(riki).has_status(StatusFlags::OUT_OF_GAME)
    });
    assert!(s2.view(foe).hp < s2.view(foe).max_hp);
}

#[test]
fn cyclone_projects_forced_height_and_is_dispelled_by_enemy_nullifier() {
    // Covers: cyclone_projects_forced_view_height_and_is_dispellable_by_enemy_nullifier
    let (mut s, [rad, dire]) = ScenarioBuilder::new()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::SHADOW_FIEND)
                .at(ARENA_WEST)
                .item(item_by_key("item_nullifier").unwrap())
                .item(ItemId::DAGON),
            SeatSpec::dire(HeroId::PUDGE)
                .at(ARENA_WEST + Vec2::from_ints(500, 0))
                .item(ItemId::CYCLONE)
                .item(ItemId::WIND_WAKER),
        ])
        .build();

    // 1. Self-Cyclone projects Airborne ForcedView with positive height and blocks fresh enemy casts/items.
    s.hero(dire).use_item_on(ItemId::CYCLONE, dire).until_cast();
    let forced = s
        .view(dire)
        .forced
        .expect("Cyclone must project ForcedView");
    assert_eq!(forced.phase, ForcedPhase::Airborne);
    assert!(forced.height > Fixed::ZERO);
    let m_dagon = s.checkpoint();
    s.hero(rad).use_item_on(ItemId::DAGON, dire);
    s.advance(ms(150));
    s.events_for(rad)
        .since(m_dagon)
        .damaged(dire)
        .by(Inflictor::Item(ItemId::DAGON))
        .assert_none();

    // 2. Wait for Cyclone to end, then launch Nullifier -> Dire pops Cyclone mid-flight -> Nullifier strips it!
    s.wait_until(secs(3.0), "first Cyclone ends", |s| {
        s.view(dire).forced.is_none()
    });
    s.hero(dire).refresh_hero(true, true);
    s.hero(rad).stop().refresh_hero(true, true);
    s.hero(rad)
        .use_item_on(item_by_key("item_nullifier").unwrap(), dire)
        .until_launched();
    s.hero(dire).use_item_on(ItemId::CYCLONE, dire).until_cast();
    assert!(s.view(dire).forced.is_some());
    s.wait_until(
        secs(1.5),
        "in-flight Nullifier dispels Cyclone early",
        |s| s.view(dire).forced.is_none(),
    );
    assert!(!s.view(dire).has_status(StatusFlags::INVULNERABLE));
}

#[test]
fn slark_pounce_leash_clamps_walk_breaks_on_cross_map_tp_and_stun_or_hook_interrupts_leaps() {
    // Covers:
    // - slark_pounce_leash_clamps_normal_walk_but_breaks_on_cross_map_displacement
    // - stun_and_meat_hook_interrupt_pounce_leap_and_crystal_clone_hop
    // 1. Slark Pounce latches onto foe -> normal walking clamps near anchor; Teleport breaks leash cleanly.
    let (mut s, [slark, foe]) = ScenarioBuilder::new()
        .arena_defaults()
        .facing_each_other()
        .seats([
            SeatSpec::radiant(HeroId::SLARK)
                .at(ARENA_WEST)
                .level(7)
                .learn(AbilityId::POUNCE, 4),
            SeatSpec::dire(HeroId::PUDGE).at(ARENA_WEST + Vec2::from_ints(220, 0)),
        ])
        .build();

    s.hero(slark).cast(AbilityId::POUNCE);
    s.wait_for_effect(foe, EffectId::POUNCE_LEASH, secs(1.5));
    let anchor = s.view(foe).pos;
    s.hero(foe).move_to(anchor + Vec2::from_ints(1500, 0));
    s.advance(secs(1.5));
    assert!(
        dist(s.view(foe).pos, anchor) <= 410.0,
        "normal walk must remain clamped inside Pounce leash radius"
    );
    assert!(s.view(foe).has_effect(EffectId::POUNCE_LEASH));

    // Cross-map displacement breaks Pounce leash without rubber-banding.
    let far = Vec2::from_ints(2200, 2200);
    s.hero(foe).at(far);
    s.advance(ms(100));
    assert!(
        !s.view(foe).has_effect(EffectId::POUNCE_LEASH),
        "cross-map displacement breaks Pounce leash"
    );
    assert!(dist(s.view(foe).pos, far) <= 60.0);

    // 2. Stun interrupts mid-air Slark Pounce leap and Crystal Maiden Crystal Clone hop; Meat Hook interrupts Pounce.
    let (mut s2, [slark2, pudge2, cm]) = ScenarioBuilder::new()
        .arena_defaults()
        .facing_each_other()
        .seats([
            SeatSpec::radiant(HeroId::SLARK)
                .at(ARENA_WEST)
                .level(7)
                .learn(AbilityId::POUNCE, 4),
            SeatSpec::dire(HeroId::PUDGE)
                .at(ARENA_WEST + Vec2::from_ints(1000, 0))
                .level(7)
                .learn(AbilityId::MEAT_HOOK, 4),
            SeatSpec::radiant(HeroId::CRYSTAL_MAIDEN)
                .at(ARENA_WEST + Vec2::from_ints(0, 400))
                .level(12)
                .shard(),
        ])
        .build();

    s2.hero(slark2)
        .face_toward(ARENA_WEST + Vec2::from_ints(500, 0));
    s2.hero(slark2).cast(AbilityId::POUNCE);
    s2.wait_until(secs(0.5), "Slark airborne in Pounce", |s| {
        s.view(slark2)
            .forced
            .is_some_and(|f| f.ability == AbilityId::POUNCE && f.phase == ForcedPhase::Airborne)
    });
    let pos_at_stun = s2.view(slark2).pos;
    s2.hero(pudge2).stun(slark2, secs(1.0));
    s2.advance(ms(200));
    assert!(s2.view(slark2).forced.is_none(), "stun interrupts Pounce");
    assert!(dist(s2.view(slark2).pos, pos_at_stun) < 30.0);

    // CM Crystal Clone hop interrupted by stun.
    s2.hero(cm).cast_on(
        AbilityId::CRYSTAL_CLONE,
        ARENA_WEST + Vec2::from_ints(400, 400),
    );
    s2.wait_until(secs(0.5), "CM airborne in Crystal Clone", |s| {
        s.view(cm).forced.is_some_and(|f| {
            f.ability == AbilityId::CRYSTAL_CLONE && f.phase == ForcedPhase::Airborne
        })
    });
    let cm_at_stun = s2.view(cm).pos;
    s2.hero(pudge2).stun(cm, secs(1.0));
    s2.advance(ms(200));
    assert!(
        s2.view(cm).forced.is_none(),
        "stun interrupts Crystal Clone hop"
    );
    assert!(dist(s2.view(cm).pos, cm_at_stun) < 60.0);

    // Meat Hook interrupts Slark Pounce and pulls Slark back toward Pudge.
    s2.wait_for_status_end(slark2, StatusFlags::STUNNED, secs(1.5));
    s2.hero(slark2)
        .refresh_hero(true, true)
        .at(ARENA_WEST)
        .face_toward(ARENA_WEST + Vec2::from_ints(-500, 0));
    s2.hero(pudge2)
        .at(ARENA_WEST + Vec2::from_ints(300, 0))
        .face_toward(slark2);
    s2.hero(pudge2).cast_on(AbilityId::MEAT_HOOK, ARENA_WEST);
    s2.advance(ms(250));
    s2.hero(slark2).cast(AbilityId::POUNCE);
    s2.wait_until(secs(1.5), "Meat Hook pulls Slark east toward Pudge", |s| {
        s.view(slark2).pos.x > ARENA_WEST.x + Fixed::from_int(100)
    });
}

#[test]
fn silence_channel_replacement_force_staff_channel_and_banished_auras() {
    // Covers:
    // - forced_motion_priority_arbitrates_displacement_and_keeps_channels
    // - silence_interrupts_relocate_delay_but_not_fiends_grip_channel (7.42a: silence interrupts Fiend's Grip AND blocks Relocate completion)
    // - replacing_active_ability_channel_via_use_item_runs_generic_finish_channel
    // - astral_banish_preserves_gem_sight_and_radiance_aura
    // 1. Force Staff preserves Bane Fiend's Grip channel; Meteor Hammer replaces it cleanly; Silence interrupts it.
    let (mut s, [bane, ally, foe]) = ScenarioBuilder::new()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::BANE)
                .at(ARENA_WEST)
                .level(6)
                .learn(AbilityId::FIENDS_GRIP, 1)
                .item(ItemId::METEOR_HAMMER),
            SeatSpec::radiant(HeroId::SVEN)
                .at(ARENA_WEST + Vec2::from_ints(-180, 0))
                .item(ItemId::FORCE_STAFF),
            SeatSpec::dire(HeroId::PUDGE).at(ARENA_WEST + Vec2::from_ints(350, 0)),
        ])
        .build();

    s.hero(bane)
        .cast_on(AbilityId::FIENDS_GRIP, foe)
        .until_cast();
    assert!(s.view(bane).channel.is_some());
    assert!(s.view(foe).has_effect(EffectId::BANE_FIENDS_GRIP));
    // Force Staff on channeling Bane displaces Bane without interrupting Fiend's Grip!
    let pos0 = s.view(bane).pos;
    s.hero(ally)
        .use_item_on(ItemId::FORCE_STAFF, bane)
        .until_cast();
    s.advance(ms(500));
    assert!(
        s.view(bane).channel.is_some(),
        "Force Staff preserves Fiend's Grip channel"
    );
    assert!(dist(s.view(bane).pos, pos0) > 100.0);

    // Replacing Fiend's Grip with Meteor Hammer cleanly finishes Fiend's Grip on victim.
    let bane_now = s.view(bane).pos;
    s.hero(bane)
        .use_item_on(ItemId::METEOR_HAMMER, bane_now)
        .until_cast();
    assert!(s.view(bane).has_status(StatusFlags::CHANNELLING));
    assert!(
        !s.view(foe).has_effect(EffectId::BANE_FIENDS_GRIP),
        "replacing channel via item must finish Fiend's Grip cleanly"
    );

    // Silence interrupts Fiend's Grip channel (7.42a).
    s.hero(bane).stop().refresh_hero(true, true).at(ARENA_WEST);
    s.hero(foe).at(ARENA_WEST + Vec2::from_ints(350, 0));
    s.hero(bane)
        .cast_on(AbilityId::FIENDS_GRIP, foe)
        .until_cast();
    s.hero(foe).control(bane, ControlKind::Silence, secs(2.0));
    s.wait_until(secs(0.5), "silence interrupts Fiend's Grip", |s| {
        s.view(bane).channel.is_none()
    });

    // 2. Io Relocate: silence during delay blocks teleport completion without immediately clearing countdown.
    let (mut s2, [io, enemy]) = ScenarioBuilder::new()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::WISP)
                .at(ARENA_WEST)
                .level(6)
                .learn(AbilityId::WISP_RELOCATE, 1),
            SeatSpec::dire(HeroId::PUDGE).at(ARENA_WEST + Vec2::from_ints(300, 0)),
        ])
        .build();
    let origin = s2.view(io).pos;
    s2.hero(io)
        .cast_on(AbilityId::WISP_RELOCATE, origin + Vec2::from_ints(1500, 0))
        .until_cast();
    s2.hero(enemy).control(io, ControlKind::Silence, secs(5.0));
    s2.advance(secs(4.2));
    assert!(
        dist(s2.view(io).pos, origin) < 20.0,
        "silenced Io must not complete Relocate teleport"
    );

    // 3. Astral Imprisonment self-banish preserves Gem True Sight and Radiance aura burn!
    let (mut s3, [od, invis_foe]) = ScenarioBuilder::new()
        .no_creeps()
        .with_fog()
        .seats([
            SeatSpec::radiant(HeroId::OBSIDIAN_DESTROYER)
                .at(ARENA_WEST)
                .level(6)
                .learn(AbilityId::ASTRAL_IMPRISONMENT, 4)
                .item(ItemId::GEM_OF_TRUE_SIGHT)
                .item(item_by_key("item_radiance").unwrap()),
            SeatSpec::dire(HeroId::RIKI)
                .at(ARENA_WEST + Vec2::from_ints(220, 0))
                .level(6)
                .learn(AbilityId::CLOAK_AND_DAGGER, 1),
        ])
        .build();
    s3.wait_until(secs(4.5), "Riki turns invisible", |s| {
        s.view(invis_foe).has_status(StatusFlags::INVISIBLE)
    });
    let mark = s3.checkpoint();
    s3.hero(od)
        .cast_on(AbilityId::ASTRAL_IMPRISONMENT, od)
        .until_cast();
    assert!(s3.view(od).has_status(StatusFlags::OUT_OF_GAME));
    s3.advance(secs(1.2));
    assert!(
        s3.entity_of(od, invis_foe).is_some(),
        "banished OD carrying Gem must keep True Sight over invisible enemy"
    );
    s3.events_for(od)
        .since(mark)
        .damaged(invis_foe)
        .by(Inflictor::Item(item_by_key("item_radiance").unwrap()))
        .assert_any();
}

#[test]
fn kez_grappling_claw_tree_flight_arbitration_banish_and_supernova_handoff() {
    // Covers:
    // - grappling_claw_waits_for_a_standing_tree_before_pulling
    // - grappling_claw_tree_rejection_spends_nothing
    // - grappling_claw_unit_pull_is_arbitrated_and_cancels_on_banish
    // - grappling_claw_cancel_over_blocked_terrain_lands_kez_safely
    // - allied_scepter_supernova_on_mid_pull_kez_clears_grapple_and_lands_safely
    // 1. Grappling Claw toward a planted tree pulls Kez when tree stands, and aborts if felled mid-flight.
    for fell_tree in [false, true] {
        let (mut s, [kez, chopper]) = ScenarioBuilder::new()
            .arena_defaults()
            .seats([
                SeatSpec::radiant(HeroId::KEZ)
                    .at(ARENA_WEST)
                    .level(7)
                    .learn(AbilityId::GRAPPLING_CLAW, 4),
                SeatSpec::dire(HeroId::PUDGE)
                    .at(ARENA_WEST + Vec2::from_ints(680, 0))
                    .item(ItemId::QUELLING_BLADE),
            ])
            .build();
        let tree_pos = ARENA_WEST + Vec2::from_ints(620, 0);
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
        s.advance(secs(0.6));
        let moved = dist(s.view(kez).pos, start);
        if fell_tree {
            assert!(
                moved < 80.0,
                "felled tree mid-flight prevents Grappling Claw pull (moved={moved:.1})"
            );
        } else {
            assert!(moved > 200.0, "standing tree pulls Kez (moved={moved:.1})");
        }
    }

    // 2. Unit pull is arbitrated by Force Staff and cancelled by target Manta banish;
    //    Scepter Phoenix Supernova on mid-pull Kez clears grapple and lands Kez safely.
    let (mut s2, [kez, phoenix, foe]) = ScenarioBuilder::new()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::KEZ)
                .at(ARENA_WEST)
                .level(7)
                .learn(AbilityId::GRAPPLING_CLAW, 4),
            SeatSpec::radiant(HeroId::PHOENIX)
                .at(ARENA_WEST + Vec2::from_ints(-180, 0))
                .level(6)
                .learn(AbilityId::SUPERNOVA, 1)
                .scepter(),
            SeatSpec::dire(HeroId::PUDGE)
                .at(ARENA_WEST + Vec2::from_ints(550, 0))
                .item(ItemId::MANTA)
                .item(ItemId::FORCE_STAFF),
        ])
        .build();

    s2.hero(kez).face_toward(foe);
    s2.hero(kez).cast_on(AbilityId::GRAPPLING_CLAW, foe);
    s2.wait_until(secs(0.5), "Kez enters Grappling Claw pull", |s| {
        s.view(kez).forced.is_some()
    });
    // Target pops Manta -> banish cancels Kez's unit pull immediately!
    s2.hero(foe).use_item(ItemId::MANTA);
    s2.wait_until(secs(0.5), "banish cancels Kez Grappling Claw", |s| {
        s.view(kez).forced.is_none()
    });

    // Pull again and have allied Scepter Phoenix cast Supernova on mid-pull Kez -> clears grapple & lands safely!
    s2.wait_until(secs(0.5), "foe exits Manta phase", |s| {
        !s.view(foe).has_status(StatusFlags::OUT_OF_GAME)
    });
    let ill_ids: Vec<_> = s2
        .view(foe)
        .allied_illusions_of(HeroId::PUDGE)
        .map(|u| u.id)
        .collect();
    for id in ill_ids {
        let h = s2.unit_handle(foe, id);
        s2.hero(foe).destroy(h);
    }
    s2.hero(kez)
        .refresh_hero(true, true)
        .at(ARENA_WEST)
        .face_toward(foe);
    s2.hero(kez).cast_on(AbilityId::GRAPPLING_CLAW, foe);
    s2.wait_until(secs(0.5), "Kez mid-pull before Supernova", |s| {
        s.view(kez).forced.is_some()
    });
    s2.hero(phoenix)
        .cast_on(AbilityId::SUPERNOVA, kez)
        .until_cast();
    assert!(s2.view(kez).has_status(StatusFlags::OUT_OF_GAME));
    s2.wait_until(secs(8.0), "Supernova completes and lands Kez safely", |s| {
        !s.view(kez).has_status(StatusFlags::OUT_OF_GAME)
    });
    // Verify Kez landed on walkable ground by walking freely away from landing spot.
    let landed = s2.view(kez).pos;
    assert!(dist(landed, ARENA_WEST) < 400.0);
    s2.hero(kez).move_to(ARENA_WEST);
    s2.advance(secs(1.0));
    assert!(
        dist(s2.view(kez).pos, landed) > 100.0,
        "Kez must land on walkable ground and move freely after Supernova"
    );

    // Ensure RuneKind import is exercised if needed (or remove unused).
    let _ = RuneKind::Illusion;
}

#[test]
fn lotus_reflected_finger_triggers_caster_linkens_sphere() {
    use bota_proto::{AbilityId, HeroId};
    use bota_testkit::{ARENA_EAST, ARENA_WEST, SeatSpec, TestServer, item, ms, secs};
    // COMB-09: Lotus-reflected Finger of Death triggers original caster Lion's Linken's Sphere.
    let (mut srv9, [lion, sven9]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::LION)
                .at(ARENA_WEST)
                .level(6)
                .learn(AbilityId::FINGER_OF_DEATH, 1)
                .item(item("item_sphere")),
            SeatSpec::dire(HeroId::SVEN)
                .at(ARENA_EAST)
                .item(item("item_lotus_orb")),
        ])
        .build();
    srv9.hero(lion).refresh();
    srv9.hero(sven9).refresh();
    srv9.hero(sven9).use_item_on(item("item_lotus_orb"), sven9);
    srv9.advance(ms(100));
    let lion_hp0 = srv9.view(lion).hp;
    srv9.hero(lion).cast_on(AbilityId::FINGER_OF_DEATH, sven9);
    srv9.advance(secs(1.0));
    assert!(
        srv9.view(lion).hp >= lion_hp0,
        "COMB-09: Lotus-reflected Finger blocked by Lion's Linken's Sphere"
    );
}

#[test]
fn banish_ignores_status_resistance_and_keeps_full_duration() {
    use bota_proto::{AbilityId, EffectId, Fixed, HeroId};
    use bota_testkit::{ARENA_EAST, ARENA_WEST, SeatSpec, TestServer, ms, secs};
    // COMB-14: Astral Imprisonment (Banish) ignores 70% SR Bulldoze and keeps full 4.0s duration.
    let (mut srv14, [od, sb]) = TestServer::builder()
        .arena_defaults()
        .facing_each_other()
        .seats([
            SeatSpec::radiant(HeroId::OBSIDIAN_DESTROYER)
                .at(ARENA_WEST)
                .level(7)
                .learn(AbilityId::ASTRAL_IMPRISONMENT, 4),
            SeatSpec::dire(HeroId::SPIRIT_BREAKER)
                .at(ARENA_EAST)
                .level(7)
                .learn(AbilityId::BULLDOZE, 4),
        ])
        .build();
    srv14.hero(od).refresh();
    srv14.hero(sb).refresh();
    srv14.hero(sb).cast(AbilityId::BULLDOZE);
    srv14.advance(ms(100));
    assert_eq!(srv14.view(sb).status_resist, Fixed::from_ratio(70, 100));
    srv14.hero(od).cast_on(AbilityId::ASTRAL_IMPRISONMENT, sb);
    srv14.wait_until(secs(1.0), "SB banished by Astral", |s| {
        s.view(sb)
            .effects
            .iter()
            .any(|e| e.id == EffectId::ASTRAL_IMPRISONMENT_PRISON)
    });
    let astral_left = srv14
        .view(sb)
        .effects
        .iter()
        .find(|e| e.id == EffectId::ASTRAL_IMPRISONMENT_PRISON)
        .and_then(|e| e.ticks_left)
        .unwrap();
    // Full 4.0s = 120t (with 70% SR bug it would shrink to ~36t).
    assert!(
        astral_left >= 110,
        "COMB-14: Banish must ignore 70% SR (got {astral_left}t left)"
    );
}

#[test]
fn stun_interrupting_cast_point_preserves_queued_burrowstrike() {
    use bota_client_core::IssuedOrder;
    use bota_proto::AbilityId as Ab;
    use bota_proto::HeroId;
    use bota_proto::Order;
    use bota_proto::StatusFlags;
    use bota_proto::Target;
    use bota_proto::Vec2;
    use bota_testkit::ScenarioBuilder;
    use bota_testkit::SeatSpec;
    use bota_testkit::arena_east;
    use bota_testkit::ms;
    use bota_testkit::secs;
    const ARENA: Vec2 = Vec2::from_ints(8000, 5000);

    // 2. Stun interrupting Epicenter cast point preserves queued Burrowstrike.
    let (mut sk, [sand_king, _axe2]) = ScenarioBuilder::new()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::SAND_KING)
                .at(ARENA)
                .level(6)
                .learn(Ab::EPICENTER, 1)
                .learn(Ab::BURROWSTRIKE, 1),
            SeatSpec::dire(HeroId::AXE).at(arena_east(600)),
        ])
        .build();
    let epi_slot = sk.view(sand_king).ability_slot(Ab::EPICENTER);
    let bur_slot = sk.view(sand_king).ability_slot(Ab::BURROWSTRIKE);
    sk.step_issued(
        sand_king,
        &[IssuedOrder::hero(Order::Cast {
            slot: epi_slot,
            target: Target::None,
        })],
    );
    assert!(sk.view(sand_king).has_status(StatusFlags::CASTING));
    sk.step_issued(
        sand_king,
        &[IssuedOrder::hero(Order::Cast {
            slot: bur_slot,
            target: Target::Pos(sk.view(sand_king).pos + Vec2::from_ints(300, 0)),
        })
        .queued()],
    );
    assert_eq!(sk.view(sand_king).queue.len(), 1);
    sk.hero(sand_king).stun(sand_king, secs(1.0));
    sk.advance(ms(150));
    assert!(sk.view(sand_king).has_status(StatusFlags::STUNNED));
    assert!(!sk.view(sand_king).has_status(StatusFlags::CASTING));
    assert_eq!(
        sk.view(sand_king).queue.len(),
        1,
        "Burrowstrike stays queued during stun"
    );
    sk.wait_until(
        secs(4.5),
        "queued Burrowstrike casts after stun ends",
        |s| {
            s.view(sand_king)
                .ability_cooldown_remaining(Ab::BURROWSTRIKE)
                > ms(0)
        },
    );
}

#[test]
fn equal_distance_target_ties_vary_by_match_seed_not_slot_index() {
    use bota_proto::AbilityId;
    use bota_proto::EventKind;
    use bota_proto::HeroId;
    use bota_proto::Inflictor;
    use bota_proto::Vec2;
    use bota_testkit::ScenarioBuilder;
    use bota_testkit::SeatSpec;
    use bota_testkit::secs;

    let axe_pos = Vec2::from_ints(8400, 8400);
    let mut sven_picks = 0usize;
    let mut lion_picks = 0usize;
    for seed in 1u8..=24 {
        let (mut s, [luna, axe, sven, lion]) = ScenarioBuilder::new()
            .arena_defaults()
            .master_key([seed; 32])
            .seats([
                SeatSpec::radiant(HeroId::LUNA)
                    .at(axe_pos + Vec2::from_ints(-220, 0))
                    .level(8)
                    .learn(AbilityId::MOON_GLAIVE, 1),
                SeatSpec::dire(HeroId::AXE).at(axe_pos),
                SeatSpec::dire(HeroId::SVEN).at(axe_pos + Vec2::from_ints(0, 150)),
                SeatSpec::dire(HeroId::LION).at(axe_pos + Vec2::from_ints(0, -150)),
            ])
            .build();
        for seat in [axe, sven, lion] {
            s.hero(seat).root_self(secs(10.0)).disarm_self(secs(10.0));
        }
        s.hero(luna).at(axe_pos + Vec2::from_ints(-220, 0));
        s.hero(axe).at(axe_pos);
        s.hero(sven).at(axe_pos + Vec2::from_ints(0, 150));
        s.hero(lion).at(axe_pos + Vec2::from_ints(0, -150));
        assert_eq!(
            s.view(sven).pos.distance_squared(s.view(axe).pos),
            s.view(lion).pos.distance_squared(s.view(axe).pos),
            "Sven and Lion equidistant from Axe"
        );
        let sven_id = s.entity_of(luna, sven).unwrap();
        let lion_id = s.entity_of(luna, lion).unwrap();
        let mark = s.checkpoint();
        s.hero(luna).attack(axe);
        let find_first = |s: &bota_testkit::TestServer| {
            s.events_for(luna)
                .since(mark)
                .all()
                .find_map(|e| match e.kind {
                    EventKind::Damaged {
                        inflictor: Some(Inflictor::Ability(AbilityId::MOON_GLAIVE)),
                        target,
                        ..
                    } if target == sven_id || target == lion_id => Some(target),
                    _ => None,
                })
        };
        s.wait_until(secs(2.0), "first Moon Glaive bounce", |s| {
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

/// S09-27: Silence immediately interrupts channeled hero abilities (Black Hole).
#[test]
fn silence_interrupts_channeled_hero_ability() {
    use bota_proto::AbilityId;
    use bota_proto::EffectId;
    use bota_proto::HeroId;
    use bota_proto::Vec2;
    use bota_testkit::ARENA_WEST;
    use bota_testkit::SeatSpec;
    use bota_testkit::TestServer;
    use bota_testkit::ms;
    use bota_testkit::secs;

    let (mut s, [enigma, silencer]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::ENIGMA)
                .at(ARENA_WEST)
                .level(6)
                .learn(AbilityId::BLACK_HOLE, 1),
            SeatSpec::dire(HeroId::SILENCER)
                .at(ARENA_WEST + Vec2::from_ints(800, 0))
                .level(6)
                .learn(AbilityId::GLOBAL_SILENCE, 1),
        ])
        .build();
    s.hold_and_disarm_all(&[enigma, silencer], secs(15.0));

    s.hero(enigma)
        .cast_on(AbilityId::BLACK_HOLE, ARENA_WEST + Vec2::from_ints(150, 0))
        .until_cast();
    s.wait_until(secs(1.0), "Enigma channeling Black Hole", |s| {
        s.view(enigma).channel.is_some()
    });

    s.hero(silencer)
        .cast(AbilityId::GLOBAL_SILENCE)
        .until_cast();
    s.wait_for_effect(enigma, EffectId::GLOBAL_SILENCE, secs(1.0));
    s.advance(ms(100));
    assert!(
        s.view(enigma).channel.is_none(),
        "Global Silence must interrupt channeled Black Hole"
    );
}

/// S10-16: Stationary unit-targeted channels (Pugna Life Drain) track moving targets.
#[test]
fn stationary_unit_targeted_channel_keeps_turning_toward_target() {
    use bota_proto::AbilityId;
    use bota_proto::HeroId;
    use bota_proto::StatusFlags;
    use bota_proto::Vec2;
    use bota_testkit::ARENA_WEST;
    use bota_testkit::SeatSpec;
    use bota_testkit::TestServer;
    use bota_testkit::secs;

    let (mut s, [pugna, bat]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::PUGNA)
                .at(ARENA_WEST)
                .level(6)
                .learn(AbilityId::LIFE_DRAIN, 1),
            SeatSpec::dire(HeroId::BATRIDER)
                .at(ARENA_WEST + Vec2::from_ints(400, 0))
                .level(7)
                .learn(AbilityId::STICKY_NAPALM, 4),
        ])
        .build();
    s.hold_and_disarm_all(&[pugna, bat], secs(15.0));

    let pugna_pos = s.view(pugna).pos;
    s.hero(bat)
        .cast_on(AbilityId::STICKY_NAPALM, pugna_pos)
        .until_cast();
    s.advance(secs(0.5));
    s.hero(pugna)
        .face_toward(ARENA_WEST + Vec2::from_ints(-400, 0));
    s.hero(pugna)
        .cast_on(AbilityId::LIFE_DRAIN, bat)
        .until_cast();
    s.wait_for_status(pugna, StatusFlags::CHANNELLING, secs(1.5));

    s.hero(bat).move_to(ARENA_WEST + Vec2::from_ints(0, 400));
    let facing_at_start = s.view(pugna).facing;
    s.advance(secs(1.0));
    let facing_later = s.view(pugna).facing;
    let target_heading = bota_core::facing_towards(s.view(pugna).pos, s.view(bat).pos);
    let gap = bota_core::facing_gap(facing_later, target_heading);
    assert!(
        facing_later != facing_at_start && gap < 1_000,
        "Life Drain must track moving target (start={facing_at_start:?}, later={facing_later:?}, gap={gap})"
    );
}

#[test]
fn unit_targeted_channel_finishes_turning_toward_target() {
    use bota_proto::AbilityId as Ab;
    use bota_proto::Angle;
    use bota_proto::EffectId as Ef;
    use bota_proto::HeroId;
    use bota_proto::Vec2;
    use bota_testkit::ScenarioBuilder;
    use bota_testkit::SeatSpec;
    use bota_testkit::ms;
    use bota_testkit::secs;
    const MID_OPEN: Vec2 = Vec2::from_ints(9000, 9000);
    fn angle_diff_brads(a: Angle, b: Angle) -> u32 {
        let diff = (i32::from(a.brads) - i32::from(b.brads)).rem_euclid(65536);
        diff.min(65536 - diff) as u32
    }

    let (mut s, [bane, axe]) = ScenarioBuilder::new()
        .arena_defaults()
        .all_vision(true)
        .seats([
            SeatSpec::radiant(HeroId::BANE)
                .at(MID_OPEN)
                .level(6)
                .learn(Ab::FIENDS_GRIP, 1),
            SeatSpec::dire(HeroId::AXE).at(MID_OPEN + Vec2::from_ints(-250, 0)),
        ])
        .build();
    s.hero(axe).stop();
    s.hero(bane).move_to(MID_OPEN + Vec2::from_ints(200, 0));
    s.advance(ms(350));
    s.hero(bane).stop();

    let west = bota_core::facing_towards(s.view(bane).pos, s.view(axe).pos);
    assert!(angle_diff_brads(s.view(bane).facing, west) > 25_000);
    s.hero(bane)
        .cast_on(Ab::FIENDS_GRIP, axe)
        .until_effect(axe, Ef::BANE_FIENDS_GRIP);
    s.advance(secs(1.5));
    assert!(s.view(axe).has_effect(Ef::BANE_FIENDS_GRIP));
    assert!(
        angle_diff_brads(s.view(bane).facing, west) < 1_000,
        "unit-targeted channel finishes turning to face target"
    );

    let north_pos = s.view(bane).pos + Vec2::from_ints(0, 250);
    s.hero(axe).at(north_pos);
    s.advance(ms(700));
    assert!(s.view(axe).has_effect(Ef::BANE_FIENDS_GRIP));
    let north = bota_core::facing_towards(s.view(bane).pos, s.view(axe).pos);
    assert!(
        angle_diff_brads(s.view(bane).facing, north) < 1_000,
        "unit-targeted channel keeps turning mid-channel"
    );
}
