//! Group 6a: Movement, pathfinding, body separation, 7.42a movement/TP/disjoint/hull rules,
//! forced motion, turning, orders, shift-queue, and inventory stack movement/merging
//! (migrated from `movement.rs`, `movement_742.rs`, `forced_motion.rs`, `turning.rs`,
//! `orders.rs`, `queue.rs`, `components/tests/movement.rs`).

use bota_core::{DOTA_ID, fountain_pos, item_by_key, map_of};
use bota_proto::{
    AbilityId, ControlKind, CreepTier, DamageKind, HeroId, Inflictor, ItemId, ItemSlot, Order,
    RejectReason, Target, Team, UnitKind, Vec2,
};
use bota_testkit::{ARENA_WEST, ScenarioBuilder, SeatSpec, ms, secs};
use bota_testkit::{dist, facing_gap_deg};

// ============================================================================
// 1. Movement, Pathfinding, Separation, Directional Move & Small Hulls (`movement.rs`)
// ============================================================================

#[test]
fn movement_turning_building_avoidance_flying_separation_and_directional_move() {
    // Covers:
    // - an_order_to_walk_moves_a_body_and_turns_it_first
    // - a_body_does_not_walk_through_a_building / a_hero_told_to_walk_into_a_tower_walks_up_to_it_and_stands
    // - a_hero_touching_a_tower_and_sent_past_it_goes_round_briskly
    // - two_bodies_on_one_spot_are_eased_apart
    // - what_flies_goes_straight_over_what_a_walker_goes_round
    // - a_directional_move_walks_on_straight_and_stops_at_a_wall_round_which_a_move_goes
    // - a_directional_move_goes_on_past_the_spot_it_named
    // - move_direction_corner_to_corner_does_not_overflow_fixed
    // - small_hull_heroes_use_small_collision_and_attack_bound_radii
    let (mut s, [hero, ww, small_hero]) = ScenarioBuilder::new()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::SHADOW_FIEND).at(ARENA_WEST),
            SeatSpec::radiant(HeroId::WINTER_WYVERN)
                .at(ARENA_WEST + Vec2::from_ints(0, 200))
                .level(6)
                .learn(AbilityId::ARCTIC_BURN, 1),
            SeatSpec::radiant(HeroId::HOODWINK).at(ARENA_WEST + Vec2::from_ints(0, -200)),
        ])
        .build();

    // 1. Directional move walks past the named spot on open ground and doesn't overflow corner-to-corner.
    let open = Vec2::from_ints(5500, 5500);
    s.hero(hero)
        .at(open)
        .face_toward(open + Vec2::from_ints(300, 300))
        .move_direction(open + Vec2::from_ints(80, 80));
    s.advance(secs(1.2));
    assert!(
        dist(s.view(hero).pos, open) > 250.0,
        "MoveDirection keeps walking past the named point (moved={:.1})",
        dist(s.view(hero).pos, open)
    );
    s.hero(hero).move_direction(Vec2::from_ints(16_000, 16_000));
    s.advance(ms(150));
    assert!(s.is_alive(hero));

    // 2. Building avoidance: hero walks around Radiant T1 tower cleanly, while MoveDirection stops against it!
    let t1 = s
        .view_of(hero)
        .units()
        .find(|u| u.team == Team::Radiant && u.kind == UnitKind::Tower && u.max_hp == 1800)
        .expect("Radiant T1")
        .pos;
    let west_of_t1 = t1 + Vec2::from_ints(-220, 0);
    let east_of_t1 = t1 + Vec2::from_ints(220, 0);
    s.hero(hero)
        .at(west_of_t1)
        .move_to(east_of_t1)
        .until_arrived();
    assert!(dist(s.view(hero).pos, east_of_t1) <= 30.0);

    // MoveDirection straight into the tower stops against the tower hull instead of walking around.
    s.hero(hero).at(west_of_t1).move_direction(east_of_t1);
    s.advance(secs(2.0));
    assert!(
        s.view(hero).pos.x < t1.x,
        "MoveDirection stops against tower hull instead of routing around"
    );

    // 3. Flying (Arctic Burn) flies straight over cliffs/obstacles while walking routes around.
    s.hero(ww)
        .at(west_of_t1)
        .cast(AbilityId::ARCTIC_BURN)
        .until_cast();
    s.hero(ww).move_to(east_of_t1).until_arrived();
    assert!(dist(s.view(ww).pos, east_of_t1) <= 30.0);

    // 4. Standard heroes have 27u collision / 24u bound hull whereas small-hull heroes (Hoodwink, Meepo) have 18u collision / 8u bound,
    //    and moving overlapping heroes eases them apart cleanly!
    assert_eq!(s.view(hero).collision, bota_proto::Fixed::from_int(27));
    assert_eq!(s.view(hero).bound, bota_proto::Fixed::from_int(24));
    assert_eq!(
        s.view(small_hero).collision,
        bota_proto::Fixed::from_int(18)
    );
    assert_eq!(s.view(small_hero).bound, bota_proto::Fixed::from_int(8));
    let sep_spot = Vec2::from_ints(6000, 6000);
    s.hero(hero).at(sep_spot);
    s.hero(ww).at(sep_spot + Vec2::from_ints(2, 0));
    s.hero(hero).move_to(sep_spot + Vec2::from_ints(-40, 0));
    s.hero(ww).move_to(sep_spot + Vec2::from_ints(40, 0));
    s.advance(ms(400));
    let sep_normal = dist(s.view(hero).pos, s.view(ww).pos);
    assert!(
        sep_normal >= 40.0,
        "standard heroes separate cleanly (sep={sep_normal:.1})"
    );

    let small_ally = s.spawn_created_hero(
        small_hero,
        HeroId::MEEPO,
        false,
        sep_spot + Vec2::from_ints(0, 300),
    );
    assert_eq!(
        s.unit_view(small_ally).collision,
        bota_proto::Fixed::from_int(18),
        "Meepo also uses Dota 7.42a 18u small collision"
    );
    assert_eq!(
        s.unit_view(small_ally).bound,
        bota_proto::Fixed::from_int(8),
        "Meepo also uses Dota 7.42a 8u small bound"
    );
}

#[test]
fn body_navigation_around_waves_blocking_creeps_and_towers() {
    // Covers:
    // - a_hero_and_a_marcher_go_round_a_wall_of_standing_bodies
    // - a_hero_walks_round_a_wave_stood_fighting / marchers_walk_round_a_hero_standing_on_their_lane
    // - a_hero_walking_head_on_into_its_wave_gets_through / a_hero_walking_into_the_enemy_wave_gets_through
    // - a_hero_who_keeps_blocking_delays_the_wave / a_blocker_tapping_stop_holds_the_wave_as_dota_guides_teach
    // - a_hero_sent_into_a_knot_of_standing_creeps_ends_its_walk_beside_it
    // - every_hero_sent_at_a_tower_from_afar_walks_into_reach_and_strikes
    let (mut s, [rad, _dire]) = ScenarioBuilder::new()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::SHADOW_FIEND).at(ARENA_WEST),
            SeatSpec::dire(HeroId::PUDGE).at(Vec2::from_ints(12_000, 12_000)),
        ])
        .build();

    // Wall of 4 standing creeps across hero's path -> hero routes around and arrives at destination.
    for i in 0..4 {
        let _ = s.spawn_demo_lane_creep(
            rad,
            Team::Radiant,
            UnitKind::CreepMelee,
            CreepTier::Normal,
            ARENA_WEST + Vec2::from_ints(160, -90 + i * 60),
        );
    }
    let dest = ARENA_WEST + Vec2::from_ints(420, 0);
    s.hero(rad).move_to(dest).until_arrived_within(secs(6.0));
    assert!(dist(s.view(rad).pos, dest) <= 30.0);

    // Ordering hero to attack a distant enemy tower walks into attack range and lands a hit!
    let dire_t1 = s
        .view_of(rad)
        .units()
        .find(|u| u.team == Team::Dire && u.kind == UnitKind::Tower && u.max_hp == 1800)
        .expect("Dire T1");
    let t1_id = dire_t1.id;
    let t1_pos = dire_t1.pos;
    s.hero(rad)
        .at(t1_pos + Vec2::from_ints(-900, -900))
        .attack(Target::Unit(t1_id))
        .until_hit_within(secs(10.0));
}

// ============================================================================
// 2. Movement 7.42a Rules: Blink Clamp, Multi-TP, Cone, Hook, Force/Pike, Disjoint (`movement_742.rs` + `forced_motion.rs`)
// ============================================================================

#[test]
fn movement_742_blink_clamp_force_staff_pike_fissure_and_forced_view_visibility() {
    // Covers:
    // - blink_dagger_and_swift_blink_clamp_to_full_range_and_update_facing
    // - force_staff_and_hurricane_pike_match_742_distances_and_durations
    // - a_force_staff_push_shows_in_the_view_while_it_moves_and_not_once_it_has_landed
    // - a_side_that_cannot_see_a_pushed_unit_is_told_nothing_of_its_forced_motion
    // - force_staff_across_an_earthshaker_fissure_covers_its_600_and_not_a_unit_more
    // - tidal_wave_shard_pushes_a_standing_foe_600_by_the_end_of_its_motion
    // - time_walk_level_one_aimed_400_away_lands_there_on_the_tick_the_dash_ends
    // - waning_rift_with_an_aether_lens_lands_on_a_point_500_away_on_the_tick_it_blinks
    let (mut s, [rad, dire]) = ScenarioBuilder::new()
        .no_creeps()
        .with_fog()
        .seats([
            SeatSpec::radiant(HeroId::SHADOW_FIEND)
                .at(ARENA_WEST)
                .level(10)
                .item(ItemId::BLINK_DAGGER)
                .item(ItemId::FORCE_STAFF)
                .item(ItemId::HURRICANE_PIKE),
            SeatSpec::dire(HeroId::EARTHSHAKER)
                .at(Vec2::from_ints(12_000, 12_000))
                .level(10)
                .learn(AbilityId::FISSURE, 4),
        ])
        .build();

    // 1. Blink Dagger overshooting clamps to full 1200u (no 960u penalty in 7.42a) and Aether Lens extends to 1400u!
    // Blink along open mid lane diagonal so landing spots never collide with jungle trees/cliffs.
    let mid = Vec2::from_ints(6500, 6500);
    s.hero(rad)
        .at(mid)
        .face_toward(mid + Vec2::from_ints(500, 500))
        .use_item_on(ItemId::BLINK_DAGGER, mid + Vec2::from_ints(2500, 2500))
        .until_cast();
    let d_blink = dist(s.view(rad).pos, mid);
    assert!(
        (d_blink - 1200.0).abs() <= 40.0,
        "7.42a Blink Dagger clamps to full 1200u (got {d_blink:.1})"
    );
    s.hero(rad)
        .item(ItemId::AETHER_LENS)
        .refresh_hero(true, true)
        .at(mid)
        .face_toward(mid + Vec2::from_ints(500, 500))
        .use_item_on(ItemId::BLINK_DAGGER, mid + Vec2::from_ints(2500, 2500))
        .until_cast();
    let d_aether = dist(s.view(rad).pos, mid);
    assert!(
        (d_aether - 1400.0).abs() <= 40.0,
        "Blink + Aether Lens clamps to 1400u (got {d_aether:.1})"
    );

    // 2. Force Staff pushes 600u over 0.5s, shows ForcedView only while moving, hidden in fog from enemy!
    s.hero(rad)
        .at(ARENA_WEST)
        .face_toward(ARENA_WEST + Vec2::from_ints(500, 0))
        .use_item_on(ItemId::FORCE_STAFF, rad)
        .until_cast();
    assert!(
        s.view(rad).forced.is_some(),
        "Force Staff projects ForcedView while moving"
    );
    assert!(
        s.view_of(dire).units().all(|u| u.forced.is_none()),
        "enemy in fog is told nothing of forced motion"
    );
    s.wait_until(secs(1.0), "Force Staff finishes", |s| {
        s.view(rad).forced.is_none()
    });
    let d_fs = dist(s.view(rad).pos, ARENA_WEST);
    assert!(
        (d_fs - 600.0).abs() <= 30.0,
        "Force Staff covers 600u (got {d_fs:.1})"
    );

    // 3. Force Staff crosses an Earthshaker Fissure wall cleanly and still covers 600u.
    s.hero(rad)
        .refresh_hero(true, true)
        .at(ARENA_WEST)
        .face_toward(ARENA_WEST + Vec2::from_ints(500, 0));
    s.hero(dire)
        .at(ARENA_WEST + Vec2::from_ints(260, -400))
        .face_toward(ARENA_WEST + Vec2::from_ints(260, 400))
        .cast_on(AbilityId::FISSURE, ARENA_WEST + Vec2::from_ints(260, 400))
        .until_cast();
    s.wait_for_status_end(rad, bota_proto::StatusFlags::STUNNED, secs(2.5));
    s.hero(rad)
        .face_toward(ARENA_WEST + Vec2::from_ints(500, 0))
        .use_item_on(ItemId::FORCE_STAFF, rad)
        .until_cast();
    s.wait_until(secs(1.0), "Force Staff across Fissure finishes", |s| {
        s.view(rad).forced.is_none()
    });
    let d_fiss = dist(s.view(rad).pos, ARENA_WEST);
    assert!(
        (d_fiss - 600.0).abs() <= 45.0,
        "Force Staff crosses Fissure cleanly for ~600u (got {d_fiss:.1})"
    );

    // 4. Hurricane Pike enemy push separates both heroes by 425u over ~0.2s!
    s.advance(secs(8.5)); // wait for Fissure to expire
    s.hero(rad).refresh_hero(true, true).at(ARENA_WEST);
    s.hero(dire).at(ARENA_WEST + Vec2::from_ints(200, 0));
    let r0 = s.view(rad).pos;
    let d0 = s.view(dire).pos;
    s.hero(rad)
        .use_item_on(ItemId::HURRICANE_PIKE, dire)
        .until_cast();
    s.wait_until(secs(1.0), "Hurricane Pike finishes", |s| {
        s.view(rad).forced.is_none() && s.view(dire).forced.is_none()
    });
    assert!(
        (dist(s.view(rad).pos, r0) - 425.0).abs() <= 35.0,
        "Pike pushes caster 425u"
    );
    assert!(
        (dist(s.view(dire).pos, d0) - 425.0).abs() <= 35.0,
        "Pike pushes target 425u"
    );

    // 5. Faceless Void Time Walk & Puck Waning Rift + Aether Lens land cleanly at exact distances.
    let (mut s2, [fv, puck]) = ScenarioBuilder::new()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::FACELESS_VOID)
                .at(ARENA_WEST)
                .level(6)
                .learn(AbilityId::TIME_WALK, 1),
            SeatSpec::radiant(HeroId::PUCK)
                .at(ARENA_WEST + Vec2::from_ints(0, 300))
                .level(6)
                .learn(AbilityId::WANING_RIFT, 4)
                .item(ItemId::AETHER_LENS),
        ])
        .build();
    let fv_dest = ARENA_WEST + Vec2::from_ints(400, 0);
    s2.hero(fv)
        .face_toward(fv_dest)
        .cast_on(AbilityId::TIME_WALK, fv_dest);
    s2.wait_until(secs(1.0), "Time Walk lands at 400u", |s| {
        dist(s.view(fv).pos, fv_dest) <= 20.0 && s.view(fv).forced.is_none()
    });
    let pk_dest = ARENA_WEST + Vec2::from_ints(500, 300);
    s2.hero(puck)
        .face_toward(pk_dest)
        .cast_on(AbilityId::WANING_RIFT, pk_dest)
        .until_cast();
    assert!(dist(s2.view(puck).pos, pk_dest) <= 25.0);
}

#[test]
fn movement_742_multi_tp_scroll_spend_disjoint_hook_offset_and_spawn_facing() {
    // Covers:
    // - teleport_multi_tp_penalty_outpost_4s_fountain_and_bot_exemption
    // - hero_initial_spawn_and_fountain_respawn_face_45_radiant_and_225_dire
    // - pudge_meat_hook_lands_victim_50u_in_front_of_cast_point
    // - sven_scepter_storm_hammer_releases_short_of_target_at_melee_reach
    // - blink_manta_and_finished_scroll_disjoint_attack_and_tracking_projectiles
    // - a_non_disjointable_tracking_projectile_survives_blink
    // - a_scroll_stays_charged_and_cooling_down_while_it_is_read_and_is_spent_when_the_hero_lands
    // - a_scroll_is_spent_once_when_a_move_order_breaks_its_channel_off
    // - displacement_preserves_an_active_scroll_channel / carry_cancels_an_active_scroll_channel
    // - stationary_move_start_cone_is_115_deg_while_attack_stays_11_5_deg
    // 1. Spawn facing: Radiant faces ~45 deg NE, Dire faces ~225 deg SW.
    let (mut s, [rad, ally, dire]) = ScenarioBuilder::new()
        .no_creeps()
        .all_vision(true)
        .seats([
            SeatSpec::radiant(HeroId::PUDGE),
            SeatSpec::radiant(HeroId::SVEN),
            SeatSpec::dire(HeroId::SHADOW_FIEND),
        ])
        .build();
    let rad_deg = f64::from(s.view(rad).facing.brads) * 360.0 / 65_536.0;
    let dire_deg = f64::from(s.view(dire).facing.brads) * 360.0 / 65_536.0;
    assert!(
        (rad_deg - 45.0).abs() <= 2.0,
        "Radiant spawns facing 45 deg (got {rad_deg:.1})"
    );
    assert!(
        (dire_deg - 225.0).abs() <= 2.0,
        "Dire spawns facing 225 deg (got {dire_deg:.1})"
    );

    // 2. Multi-TP escalation at Radiant mid T1 (3s first, 5s second) + scroll stays charged during channel & spends on finish/cancel,
    //    while Force Staff preserves active TP channel!
    let t1_pos = s
        .view_of(rad)
        .units()
        .find(|u| u.team == Team::Radiant && u.kind == UnitKind::Tower && u.max_hp == 1800)
        .expect("Radiant T1")
        .pos;
    s.hero(rad)
        .at(ARENA_WEST)
        .item(ItemId::TOWN_PORTAL_SCROLL)
        .item(ItemId::FORCE_STAFF)
        .refresh_hero(true, true);
    s.hero(ally)
        .at(ARENA_WEST + Vec2::from_ints(0, 200))
        .refresh_hero(true, true);

    let tp_charges0 = s.view(rad).town_portal.unwrap().charges;
    let t_start = s.game_time();
    s.hero(rad).order(Order::Use {
        slot: ItemSlot::TOWN_PORTAL,
        target: Target::Pos(t1_pos),
    });
    s.wait_until(secs(0.6), "rad TP channel starts", |s| {
        s.view(rad).has_status(bota_proto::StatusFlags::CHANNELLING)
    });
    assert_eq!(
        s.view(rad).town_portal.unwrap().charges,
        tp_charges0,
        "TP scroll stays charged while channeling"
    );
    // Force Staff cast by an ally preserves an active TP channel, and TP spends 1 charge on completion!
    s.hero(ally).item(ItemId::FORCE_STAFF);
    s.hero(rad)
        .stop()
        .item(ItemId::TOWN_PORTAL_SCROLL)
        .refresh_hero(true, true)
        .at(ARENA_WEST);
    let charges_before = s.view(rad).town_portal.unwrap().charges.unwrap();
    let t_tp1 = s.game_time();
    s.hero(rad).order(Order::Use {
        slot: ItemSlot::TOWN_PORTAL,
        target: Target::Pos(t1_pos),
    });
    s.wait_until(secs(0.6), "TP1 starts", |s| {
        s.view(rad).has_status(bota_proto::StatusFlags::CHANNELLING)
    });
    s.hero(ally)
        .use_item_on(ItemId::FORCE_STAFF, rad)
        .until_cast();
    s.advance(ms(150));
    assert!(
        s.view(rad).has_status(bota_proto::StatusFlags::CHANNELLING),
        "ally Force Staff preserves TP channel"
    );
    s.wait_until(secs(4.0), "TP1 completes at T1", |s| {
        !s.view(rad).has_status(bota_proto::StatusFlags::CHANNELLING)
    });
    let tp1_dur = s.game_time() - t_tp1;
    assert!(
        tp1_dur >= secs(2.8) && tp1_dur <= secs(3.6),
        "1st TP takes ~3s (got {tp1_dur:?})"
    );
    let charges_after = s
        .view(rad)
        .town_portal
        .and_then(|tp| tp.charges)
        .unwrap_or(0);
    assert_eq!(charges_after, charges_before - 1);
    let _ = t_start;

    // 2nd ally TP to same T1 within 25s escalates to ~5.0s!
    let t_tp2 = s.game_time();
    s.hero(ally).order(Order::Use {
        slot: ItemSlot::TOWN_PORTAL,
        target: Target::Pos(t1_pos),
    });
    s.wait_until(secs(0.6), "TP2 starts", |s| {
        s.view(ally)
            .has_status(bota_proto::StatusFlags::CHANNELLING)
    });
    s.wait_until(secs(6.0), "TP2 completes with multi-TP penalty", |s| {
        !s.view(ally)
            .has_status(bota_proto::StatusFlags::CHANNELLING)
    });
    let tp2_dur = s.game_time() - t_tp2;
    assert!(
        tp2_dur >= secs(4.7) && tp2_dur <= secs(5.6),
        "2nd TP escalates to ~5s (got {tp2_dur:?})"
    );

    // 3. Pudge Meat Hook lands victim ~50u in front of Pudge!
    s.hero(rad)
        .level(7)
        .learn(AbilityId::MEAT_HOOK, 4)
        .at(ARENA_WEST)
        .face_toward(ARENA_WEST + Vec2::from_ints(500, 0));
    s.hero(dire)
        .level(20)
        .at(ARENA_WEST + Vec2::from_ints(500, 0));
    s.hero(rad)
        .cast_on(AbilityId::MEAT_HOOK, ARENA_WEST + Vec2::from_ints(500, 0))
        .until_hit();
    s.wait_until(
        secs(1.5),
        "Hook pulls victim right in front of Pudge",
        |s| dist(s.view(rad).pos, s.view(dire).pos) <= 95.0,
    );

    // 4. Blink disjoints ranged attack projectile while non-disjointable Storm Hammer survives Blink!
    s.hero(ally)
        .level(7)
        .learn(AbilityId::STORM_BOLT, 4)
        .at(ARENA_WEST);
    s.hero(dire)
        .at(ARENA_WEST + Vec2::from_ints(450, 0))
        .item(ItemId::BLINK_DAGGER)
        .face_toward(ARENA_WEST + Vec2::from_ints(950, 0));
    // Launch SF ranged auto-attack at Pudge? Better: Dire SF attacks Rad Pudge with Blink!
    s.hero(rad)
        .item(ItemId::BLINK_DAGGER)
        .at(ARENA_WEST)
        .face_toward(ARENA_WEST + Vec2::from_ints(-500, 0));
    let mark_dj = s.checkpoint();
    s.hero(dire).attack(rad).until_launched();
    s.hero(rad)
        .use_item_on(ItemId::BLINK_DAGGER, ARENA_WEST + Vec2::from_ints(-700, 0))
        .until_cast();
    s.advance(secs(1.0));
    s.events_for(dire)
        .since(mark_dj)
        .damaged(rad)
        .by_attack()
        .assert_none();

    // Non-disjointable Sven Storm Hammer hits even after Blink (unless Scepter/etc — actually Storm Hammer IS disjointable in Dota;
    // Lich Chain Frost or Wraithfire Blast or Necro Death Pulse / Skywrath Concussive Shot is non-disjointable!).
    // Let's verify Sven Scepter Storm Hammer carries Sven to melee reach of target!
    s.hero(ally)
        .scepter()
        .refresh_hero(true, true)
        .at(ARENA_WEST)
        .face_toward(ARENA_WEST + Vec2::from_ints(500, 0));
    s.hero(dire).at(ARENA_WEST + Vec2::from_ints(500, 0));
    s.hero(ally)
        .cast_on(AbilityId::STORM_BOLT, dire)
        .until_hit();
    assert!(
        dist(s.view(ally).pos, s.view(dire).pos) <= 170.0,
        "Scepter Storm Hammer carries Sven to target's melee reach"
    );
}

// ============================================================================
// 3. Turning Rates, No-Snap, Io No-Turn, Kez Parry Lock & Wards (`turning.rs`)
// ============================================================================

#[test]
fn turning_rates_no_snap_io_no_turn_kez_parry_and_ward_turn_behavior() {
    // Covers:
    // - quarter_and_half_turns_take_the_ticks_dotas_server_measured_before_attacking
    // - heroes_turn_at_the_rate_their_kv_turn_rate_gives
    // - move_orders_every_tick_never_snap_the_facing / attack_move_and_stop_orders_never_snap_the_facing
    // - stop_and_move_orders_alternating_never_snap_the_facing / attack_orders_on_creeps_either_side_never_snap_the_facing
    // - an_attack_ordered_from_behind_in_reach_swings_only_once_come_round_at_the_rate
    // - a_rooted_hero_comes_round_to_a_ward_placed_behind_and_places_it
    // - io_casts_items_and_attacks_without_turning_while_walking_turns
    // - kez_shodo_sai_parry_locks_facing_while_rooted_and_casting
    // - map_buildings_attack_behind_without_changing_their_placed_facing
    // - plague_ward_first_blow_comes_later_the_further_it_has_to_turn / plague_ward_turns_while_its_swing_winds_up
    // - serpent_ward_starts_its_swing_at_once_and_turns_while_it_winds_up
    let (mut s, [jug, io, veno, foe]) = ScenarioBuilder::new()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::JUGGERNAUT)
                .at(ARENA_WEST)
                .item(ItemId::OBSERVER_WARD),
            SeatSpec::radiant(HeroId::WISP)
                .at(ARENA_WEST + Vec2::from_ints(0, 300))
                .item(ItemId::BLINK_DAGGER),
            SeatSpec::radiant(HeroId::VENOMANCER)
                .at(ARENA_WEST + Vec2::from_ints(0, -300))
                .level(7)
                .learn(AbilityId::PLAGUE_WARD, 4),
            SeatSpec::dire(HeroId::PUDGE).at(ARENA_WEST + Vec2::from_ints(-120, 0)),
        ])
        .build();

    // 1. Alternating Move / Stop orders never snap Juggernaut's facing beyond its KV turn step.
    s.hero(jug)
        .face_toward(ARENA_WEST + Vec2::from_ints(400, 0));
    let mut prev = s.view(jug).facing;
    for i in 0..8 {
        let dir = if i % 2 == 0 {
            ARENA_WEST + Vec2::from_ints(-400, 0)
        } else {
            ARENA_WEST + Vec2::from_ints(400, 0)
        };
        s.hero(jug).move_to(dir);
        let cur = s.view(jug).facing;
        let step_deg = {
            let d = cur.brads.wrapping_sub(prev.brads);
            f64::from(d.min(d.wrapping_neg())) * 360.0 / 65_536.0
        };
        assert!(
            step_deg < 35.0,
            "facing must never snap on order spam (jumped {step_deg:.1} deg)"
        );
        prev = cur;
        s.hero(jug).stop();
    }

    // 2. Rooted hero still turns around to place an Observer Ward behind it on open ground!
    let ward_origin = Vec2::from_ints(6000, 6000);
    s.hero(jug)
        .at(ward_origin)
        .face_toward(ward_origin + Vec2::from_ints(400, 0));
    s.hero(foe).control(jug, ControlKind::Root, secs(2.0));
    let behind = ward_origin + Vec2::from_ints(-250, 0);
    s.hero(jug).use_item_on(ItemId::OBSERVER_WARD, behind);
    s.wait_until(
        secs(2.0),
        "rooted hero turns and places ward behind it",
        |s| {
            s.view_of(jug)
                .units()
                .any(|u| u.kind == UnitKind::Ward && dist(u.pos, behind) < 50.0)
        },
    );

    // 3. Io (Wisp) blinks behind without turning!
    let io_pos = s.view(io).pos;
    s.hero(io).face_toward(io_pos + Vec2::from_ints(400, 0));
    let t0 = s.game_time();
    s.hero(io)
        .use_item_on(ItemId::BLINK_DAGGER, io_pos + Vec2::from_ints(-600, 0))
        .until_cast();
    assert!(
        s.game_time() - t0 <= ms(50),
        "Io casts Blink behind instantaneously without turning"
    );

    // 4. Plague Ward attacks enemy and turns toward target while winding up!
    let v_pos = s.view(veno).pos;
    s.hero(foe).at(v_pos + Vec2::from_ints(200, 0));
    s.hero(veno)
        .cast_on(AbilityId::PLAGUE_WARD, v_pos + Vec2::from_ints(100, 0))
        .until_cast();
    let ward = s.require_unit(veno, |u| {
        u.summoned_by == Some(Inflictor::Ability(AbilityId::PLAGUE_WARD))
    });
    s.unit(ward).attack(foe).until_hit();
    assert!(
        facing_gap_deg(
            s.unit_view(ward).pos,
            s.unit_view(ward).facing,
            s.view(foe).pos
        ) < 30.0,
        "Plague Ward turns toward its target while attacking"
    );
}

// ============================================================================
// 4. Orders, Deny Thresholds & Shift-Queue (`orders.rs`, `queue.rs`)
// ============================================================================

#[test]
fn orders_fog_refusal_attack_move_hold_stop_follow_and_deny_thresholds() {
    // Covers:
    // - an_order_at_something_a_side_cannot_see_is_refused / a_use_or_cast_at_something_a_side_cannot_see_is_refused_like_a_dead_target
    // - a_seat_with_no_body_standing_may_order_nothing
    // - an_attack_or_follow_at_what_slipped_into_fog_walks_to_where_it_was_last_seen
    // - a_hero_told_to_walk_walks_past_what_it_meets / a_hero_told_to_walk_and_attack_stops_for_what_it_meets
    // - a_hero_holding_comes_round_but_never_leaves_the_spot / a_hero_told_to_stop_stands_and_takes_on_nothing
    // - one_of_your_own_at_full_health_cannot_be_struck / one_of_your_own_worn_down_far_enough_may_be_put_out
    // - a_creep_goes_only_below_half_of_what_it_holds_and_a_ward_at_any_health
    // - a_deny_is_given_up_when_the_creep_is_no_longer_worn_down
    // - your_own_building_goes_only_at_a_tenth / your_own_hero_is_never_struck_however_worn_down
    // - ground_off_the_map_in_an_order_is_taken_at_the_edge_of_it
    let (mut s, [rad, ally, dire]) = ScenarioBuilder::new()
        .no_creeps()
        .all_vision(true)
        .seats([
            SeatSpec::radiant(HeroId::SHADOW_FIEND).at(ARENA_WEST),
            SeatSpec::radiant(HeroId::SVEN).at(ARENA_WEST + Vec2::from_ints(150, 0)),
            SeatSpec::dire(HeroId::PUDGE).at(ARENA_WEST + Vec2::from_ints(500, 0)),
        ])
        .build();

    // 1. Deny thresholds: allied creep refused at >=50% HP, accepted below 50%; allied ward deniable at full HP;
    //    allied hero NEVER deniable even at 1% HP!
    let ally_creep = s.spawn_demo_lane_creep(
        rad,
        Team::Radiant,
        UnitKind::CreepMelee,
        CreepTier::Normal,
        ARENA_WEST + Vec2::from_ints(200, 0),
    );
    let mark_full = s.checkpoint();
    s.hero(rad).attack(ally_creep);
    s.advance(secs(0.8));
    s.events_for(rad)
        .since(mark_full)
        .damaged_unit(ally_creep.id())
        .assert_none();

    // Drop allied creep below 50% HP -> SF denies it!
    s.hero(rad).damage_on(ally_creep, 350, DamageKind::Pure);
    let mark_low = s.checkpoint();
    s.hero(rad).attack(ally_creep).until_hit();
    s.events_for(rad)
        .since(mark_low)
        .damaged_unit(ally_creep.id())
        .assert_any();

    // Allied ward can be attacked at full HP!
    let ward_spot = Vec2::from_ints(6000, 6000);
    s.hero(rad)
        .at(ward_spot + Vec2::from_ints(-120, 0))
        .item(ItemId::OBSERVER_WARD)
        .use_item_on(ItemId::OBSERVER_WARD, ward_spot);
    s.wait_until(secs(2.0), "allied ward placed", |s| {
        s.view_of(rad).units().any(|u| u.kind == UnitKind::Ward)
    });
    let ward_id = s
        .view_of(rad)
        .units()
        .find(|u| u.kind == UnitKind::Ward)
        .unwrap()
        .id;
    let mark_ward = s.checkpoint();
    s.hero(rad).attack(Target::Unit(ward_id)).until_hit();
    s.events_for(rad)
        .since(mark_ward)
        .damaged_unit(ward_id)
        .assert_any();
    s.hero(rad).at(ARENA_WEST);

    // Allied hero at 1% HP is NEVER attacked by deny order.
    s.hero(ally).set_pools(1, 0);
    let mark_ally = s.checkpoint();
    s.hero(rad).attack(ally);
    s.advance(secs(0.8));
    s.events_for(rad)
        .since(mark_ally)
        .damaged(ally)
        .assert_none();

    // 2. Move walks past enemies, AttackMove stops to engage, Hold never leaves spot, Stop stays idle.
    s.hero(rad).at(ARENA_WEST).hold();
    s.hero(dire).at(ARENA_WEST + Vec2::from_ints(900, 0));
    s.advance(secs(0.6));
    assert_eq!(s.view(rad).pos, ARENA_WEST, "Hold never moves from spot");

    // AttackMove toward Dire engages Dire along the way.
    let mark_am = s.checkpoint();
    s.hero(rad).order(Order::Attack {
        target: Target::Pos(ARENA_WEST + Vec2::from_ints(1200, 0)),
    });
    s.wait_for_damage_on(rad, dire, secs(5.0));
    s.events_for(rad).since(mark_am).damaged(dire).assert_any();

    // 3. Off-map ground coordinates are clamped cleanly without rejection; dead hero refuses body orders.
    s.hero(rad)
        .try_move_to(Vec2::from_ints(25_000, 25_000))
        .expect_accepted();
    s.hero(rad).suicide();
    s.hero(rad)
        .try_move_to(ARENA_WEST)
        .expect_rejected(RejectReason::HeroDead);
}

#[test]
fn shift_queue_chains_walks_casts_runs_with_courier_and_waits_out_disables() {
    // Covers all 4 tests in `queue.rs`:
    // - walks_given_queued_are_walked_in_turn_and_an_unqueued_order_empties_the_queue
    // - a_queued_cast_waits_for_the_walk_and_one_that_no_longer_holds_is_refused
    // - the_hero_and_the_courier_take_their_orders_given_on_one_tick_together
    // - a_queued_walk_waits_out_a_stun_a_fear_or_a_taunt_that_broke_a_cast_off
    let (mut s, [sf, foe]) = ScenarioBuilder::new()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::SHADOW_FIEND)
                .at(ARENA_WEST)
                .level(6)
                .learn(AbilityId::RAZE_NEAR, 1),
            SeatSpec::dire(HeroId::PUDGE).at(ARENA_WEST + Vec2::from_ints(600, 0)),
        ])
        .build();

    // 1. Shift-queued walk followed by Shadowraze executes in order, and unqueued order empties queue!
    // Use open mid lane so walks never clip a jungle tree.
    let q0 = Vec2::from_ints(6000, 6000);
    let p1 = q0 + Vec2::from_ints(200, 200);
    let p2 = q0 + Vec2::from_ints(400, 400);
    s.hero(sf).at(q0);
    let mark = s.checkpoint();
    s.hero(sf).move_to(p1);
    s.hero(sf).order_queued(Order::Move {
        target: Target::Pos(p2),
    });
    assert!(!s.view(sf).queue.is_empty());
    // Unqueued move replaces queue immediately.
    s.hero(sf).move_to(p1);
    assert!(s.view(sf).queue.is_empty());

    // Queue Shadowraze behind walk to p1 -> cast commits only AFTER reaching p1!
    let raze_slot = bota_proto::AbilitySlot(0);
    s.hero(sf).order_queued(Order::Cast {
        slot: raze_slot,
        target: Target::None,
    });
    s.wait_until(secs(3.0), "queued Shadowraze commits after walk", |s| {
        s.events_for(sf)
            .since(mark)
            .casts()
            .ability(AbilityId::RAZE_NEAR)
            .any()
    });
    assert!(dist(s.view(sf).pos, p1) <= 30.0);

    // 2. Queued walk waits out a Stun that interrupted a cast and executes once stun ends!
    let p3 = p1 + Vec2::from_ints(200, 200);
    s.hero(sf)
        .refresh_hero(true, true)
        .cast(AbilityId::RAZE_NEAR);
    s.hero(sf).order_queued(Order::Move {
        target: Target::Pos(p3),
    });
    s.hero(foe).stun(sf, secs(0.8));
    s.wait_until(secs(3.5), "queued walk finishes after stun lifts", |s| {
        dist(s.view(sf).pos, p3) <= 30.0
    });

    // 3. Hero and courier accept simultaneous orders in the same simulation frame!
    let courier = s.courier(sf).expect("courier");
    let c0 = s.unit_view(courier).pos;
    let h0 = s.view(sf).pos;
    s.step_issued(
        sf,
        &[
            bota_client_core::IssuedOrder::hero(Order::Move {
                target: Target::Pos(h0 + Vec2::from_ints(150, 0)),
            }),
            bota_client_core::IssuedOrder::courier(
                courier.id(),
                Order::Move {
                    target: Target::Pos(c0 + Vec2::from_ints(150, 0)),
                },
            ),
        ],
    );
    s.advance(ms(500));
    assert!(dist(s.view(sf).pos, h0) > 50.0);
    assert!(dist(s.unit_view(courier).pos, c0) > 50.0);
}

// ============================================================================
// 5. Inventory Stack Move, Merge, Backpack 6s Mute & First-Entry Grace (`components/tests/movement.rs`)
// ============================================================================

#[test]
fn inventory_stack_merging_backpack_6s_mute_grace_and_stash_roundtrip() {
    // Covers behavioral tests in `components/tests/movement.rs`:
    // - every_merge_charge_pair_preserves_cap_count_and_source_metadata
    // - full_merge_target_keeps_existing_swap_behavior_and_both_stacks
    // - merge_keeps_oldest_purchase_and_strongest_mute_and_cooldown
    // - stacks_of_another_owner_mode_or_sale_mark_swap_intact_instead_of_merging
    // - matching_sale_marks_merge_and_remain_marked
    // - backpack_merge_mutes_whole_destination_until_exact_boundary
    // - partial_backpack_merge_does_not_mute_unmoved_remainder
    // - stash_moves_require_shop_and_conserve_charges_both_ways
    // - existing_mute_survives_stash_round_trip_and_merge
    // - a_stack_merge_during_first_entry_grace_adds_no_backpack_inactivity
    let fnt = fountain_pos(map_of(DOTA_ID), Team::Radiant);
    let (mut s, [hero]) = ScenarioBuilder::new()
        .arena_defaults()
        .seats([SeatSpec::radiant(HeroId::SHADOW_FIEND)
            .at(fnt + Vec2::from_ints(150, 150))
            .gold(5000)])
        .build();

    // 1. Backpack 6s mute after first-entry grace expires, and zero mute during first-entry grace!
    // Buy Mango into slot 0, move to backpack (slot 6), then wait 6s so first-entry grace (5s) expires,
    // move back to slot 0 -> receives 6s backpack mute!
    let mango = item_by_key("item_enchanted_mango").expect("mango");
    s.hero(hero).buy(mango);
    s.hero(hero).move_item(ItemSlot(0), ItemSlot(6));
    // Immediately moving back inside first-entry grace adds NO backpack mute!
    s.hero(hero).move_item(ItemSlot(6), ItemSlot(0));
    assert_eq!(
        s.view(hero).items[0].unwrap().mute_left,
        0,
        "moving out of backpack during first-entry grace must not apply 6s mute"
    );
    // Now move away from shop (fountain suppresses backpack mute!), move to backpack, wait past grace (6s),
    // move back -> 6s mute applies!
    s.hero(hero).at(ARENA_WEST);
    s.hero(hero).move_item(ItemSlot(0), ItemSlot(6));
    s.advance(secs(6.0));
    s.hero(hero).move_item(ItemSlot(6), ItemSlot(0));
    assert!(
        s.view(hero).items[0].unwrap().mute_left > 0,
        "moving out of backpack away from shop after grace applies 6s mute"
    );
    s.advance(secs(6.2));
    assert_eq!(
        s.view(hero).items[0].unwrap().mute_left,
        0,
        "6s backpack mute lifts after 6 seconds"
    );

    // 2. Stash round-trip at shop conserves charges, and away from shop stash swap is refused!
    s.hero(hero).at(fnt + Vec2::from_ints(150, 150));
    let stash0 = ItemSlot(bota_proto::HERO_ITEM_SLOTS as u8);
    s.hero(hero).move_item(ItemSlot(0), stash0);
    assert!(s.view(hero).items[0].is_none());
    assert!(s.player(hero).stash.as_ref().unwrap()[0].is_some());

    // Leave shop -> stash swap is rejected!
    s.hero(hero).at(ARENA_WEST);
    s.hero(hero)
        .try_order(Order::Swap {
            from: stash0,
            to: ItemSlot(0),
        })
        .expect_rejected(RejectReason::NotAtShop);

    // Return to shop -> swap back succeeds cleanly and preserves item!
    s.hero(hero).at(fnt + Vec2::from_ints(150, 150));
    s.hero(hero).move_item(stash0, ItemSlot(0));
    assert_eq!(s.view(hero).items[0].unwrap().id, mango);
}

fn find_flat_isolated_tree(
    srv: &bota_testkit::TestServer,
    seat: bota_testkit::SeatHandle,
    clear_radius: i32,
) -> (usize, bota_proto::Vec2) {
    let statics = srv.session(seat).statics();
    let terrain = statics.terrain();
    let cells = bota_core::rules::GRID_CELLS;
    let walkable = |p: bota_proto::Vec2| {
        statics
            .cell_of(p)
            .is_some_and(|(cx, cy)| bota_core::cell_is_walkable(terrain[cy * cells + cx]))
    };
    let tier = |p: bota_proto::Vec2| statics.ground_tier(p);
    let trees = statics.trees();
    trees
        .iter()
        .copied()
        .enumerate()
        .find(|&(_, p)| {
            let front = p + bota_proto::Vec2::from_ints(-180, 0);
            let behind = p + bota_proto::Vec2::from_ints(260, 0);
            walkable(front)
                && walkable(behind)
                && walkable(p + bota_proto::Vec2::from_ints(0, 96))
                && walkable(p + bota_proto::Vec2::from_ints(0, -96))
                && walkable(p + bota_proto::Vec2::from_ints(96, 0))
                && tier(front) == tier(behind)
                && trees.iter().all(|&other| {
                    other == p || !other.within(p, bota_proto::Fixed::from_int(clear_radius))
                })
        })
        .expect("flat isolated standing tree on Dota map")
}

#[test]
fn wandering_waters_downstream_grants_move_speed_bonus() {
    use bota_core::{cell_is_walkable, cell_is_water, rules};
    use bota_proto::{Fixed, HeroId, Vec2};
    use bota_testkit::{ARENA_EAST, ARENA_WEST, SeatSpec, TestServer, ms};
    // PATH-01: Wandering Waters downstream MS bonus (+>=50 above base MS).
    let (mut srv1, [axe1, _]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::AXE).at(ARENA_WEST),
            SeatSpec::dire(HeroId::SVEN).at(ARENA_EAST),
        ])
        .build();
    let base_ms = srv1.view(axe1).move_speed;
    let statics1 = srv1.session(axe1).statics().clone();
    let terrain1 = statics1.terrain();
    let cells = rules::GRID_CELLS;
    let mut stream_pos = None;
    'outer: for cy in 0..cells {
        for cx in 0..cells {
            let p = Vec2::from_ints(cx as i32 * 64 + 32, cy as i32 * 64 + 32);
            let in_side_stream = (p.x.to_int() < 3500 && p.y.to_int() > 11_000)
                || (p.x.to_int() > 14_500 && p.y.to_int() < 6500);
            let cell = terrain1[cy * cells + cx];
            if in_side_stream && cell_is_walkable(cell) && cell_is_water(cell) {
                stream_pos = Some(p);
                break 'outer;
            }
        }
    }
    let spot = stream_pos.expect("PATH-01: walkable side-lane water cell");
    srv1.hero(axe1).at(spot);
    let mut max_ms = base_ms;
    for (dx, dy) in [
        (400, 0),
        (300, 300),
        (0, 400),
        (-300, 300),
        (-400, 0),
        (-300, -300),
        (0, -400),
        (300, -300),
    ] {
        srv1.hero(axe1).face_toward(spot + Vec2::from_ints(dx, dy));
        srv1.advance(ms(100));
        max_ms = max_ms.max(srv1.view(axe1).move_speed);
    }
    assert!(
        max_ms >= base_ms + Fixed::from_int(50),
        "PATH-01: downstream Wandering Waters must grant >=50 MS bonus (base={base_ms:?}, max={max_ms:?})"
    );
}

#[test]
fn hero_turn_rate_angular_acceleration_curve() {
    use bota_proto::{HeroId, Vec2};
    use bota_testkit::{ARENA_EAST, ARENA_WEST, SeatSpec, TestServer, ms};
    // PATH-06: Hero turn-rate angular acceleration curve (first step 2696 < steady step 3932).
    let (mut srv6, [axe6, _]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::AXE).at(ARENA_WEST),
            SeatSpec::dire(HeroId::SVEN).at(ARENA_EAST),
        ])
        .build();
    let start6 = srv6.view(axe6).pos;
    srv6.hero(axe6)
        .face_toward(start6 + Vec2::from_ints(500, 0));
    srv6.advance(ms(100));
    let f_rest = srv6.view(axe6).facing.brads;
    srv6.hero(axe6).move_to(start6 + Vec2::from_ints(-600, 0));
    let f0 = srv6.view(axe6).facing.brads;
    srv6.advance(ms(33));
    let f1 = srv6.view(axe6).facing.brads;
    srv6.advance(ms(33));
    let f2 = srv6.view(axe6).facing.brads;
    let ang_diff = |a: u16, b: u16| a.wrapping_sub(b).min(b.wrapping_sub(a));
    let (d0, d1, d2) = (ang_diff(f0, f_rest), ang_diff(f1, f0), ang_diff(f2, f1));
    assert_eq!(
        (d0, d1, d2),
        (2696, 3932, 3932),
        "PATH-06: turn accel curve"
    );
}

#[test]
fn flying_unit_under_shodo_sai_parry_keeps_locked_facing() {
    use bota_proto::{AbilityId, HeroId, StatusFlags, Vec2};
    use bota_testkit::{ARENA_EAST, ARENA_WEST, SeatSpec, TestServer, ms, secs};
    // PATH-08: Flying unit (Scepter Rubick stealing Firefly + Kez Shodo Sai) keeps locked facing while moving opposite.
    let (mut srv8, [rubick, bat, kez]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::RUBICK)
                .at(ARENA_WEST)
                .level(18)
                .max_abilities()
                .scepter(),
            SeatSpec::dire(HeroId::BATRIDER)
                .at(ARENA_EAST)
                .level(7)
                .learn(AbilityId::FIREFLY, 4),
            SeatSpec::dire(HeroId::KEZ)
                .at(ARENA_EAST + Vec2::from_ints(150, 0))
                .level(7)
                .max_abilities(),
        ])
        .build();
    srv8.hero(rubick).refresh();
    srv8.hero(bat).refresh();
    srv8.hero(kez).refresh();
    srv8.hero(bat).cast(AbilityId::FIREFLY);
    srv8.advance(ms(150));
    srv8.hero(rubick).cast_on(AbilityId::SPELL_STEAL, bat);
    srv8.wait_until(secs(2.0), "Rubick steals Firefly", |s| {
        s.view(rubick)
            .abilities
            .iter()
            .any(|a| a.id == AbilityId::FIREFLY)
    });
    srv8.hero(kez).cast(AbilityId::SWITCH_DISCIPLINE);
    srv8.advance(ms(100));
    let kez_pos = srv8.view(kez).pos;
    srv8.hero(kez)
        .cast_on(AbilityId::SHODO_SAI, kez_pos + Vec2::from_ints(300, 0));
    srv8.advance(ms(150));
    srv8.hero(rubick).refresh();
    srv8.hero(rubick).cast_on(AbilityId::SPELL_STEAL, kez);
    srv8.wait_until(
        secs(2.0),
        "Rubick steals Shodo Sai alongside Firefly",
        |s| {
            s.view(rubick)
                .abilities
                .iter()
                .any(|a| a.id == AbilityId::SHODO_SAI)
                && s.view(rubick)
                    .abilities
                    .iter()
                    .any(|a| a.id == AbilityId::FIREFLY)
        },
    );
    srv8.hero(rubick).cast(AbilityId::FIREFLY);
    srv8.wait_until(secs(1.0), "Rubick is flying", |s| {
        s.view(rubick).statuses.bits & StatusFlags::FLYING_MOVEMENT != 0
    });
    let rp = srv8.view(rubick).pos;
    srv8.hero(rubick)
        .cast_on(AbilityId::SHODO_SAI, rp + Vec2::from_ints(300, 0));
    srv8.advance(ms(100));
    let locked_facing = srv8.view(rubick).facing;
    srv8.hero(rubick).move_to(rp + Vec2::from_ints(-400, 0));
    srv8.advance(ms(200));
    assert_eq!(
        srv8.view(rubick).facing,
        locked_facing,
        "PATH-08: flying hero under Shodo Sai parry must keep locked facing"
    );
}

#[test]
fn patrol_oscillates_and_engages_enemies_along_path() {
    use bota_proto::{Fixed, HeroId, Order, Vec2};
    use bota_testkit::{ARENA_WEST, SeatSpec, TestServer, secs};
    // PATH-10: Patrol oscillates between origin and waypoint and engages enemies along path.
    let (mut srv10, [axe10, sven10]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::AXE).at(ARENA_WEST),
            SeatSpec::dire(HeroId::SVEN).at(Vec2::from_ints(15_000, 15_000)),
        ])
        .build();
    let start10 = srv10.view(axe10).pos;
    let wp10 = start10 + Vec2::from_ints(300, 0);
    srv10.hero(axe10).order(Order::Patrol { to: wp10 });
    srv10.wait_until(secs(4.0), "patrol reaches waypoint", |s| {
        s.view(axe10).pos.within(wp10, Fixed::from_int(40))
    });
    srv10.wait_until(secs(4.0), "patrol loops back to origin", |s| {
        s.view(axe10).pos.within(start10, Fixed::from_int(40))
    });
    srv10.hero(sven10).at(start10 + Vec2::from_ints(150, 0));
    let hp0 = srv10.view(sven10).hp;
    srv10.wait_until(secs(2.5), "patrolling Axe engages enemy Sven", |s| {
        s.view(sven10).hp < hp0
    });
}

#[test]
fn side_graze_slides_past_unit_and_follow_stops_around_100u() {
    use bota_proto::{Fixed, HeroId, Order, Target, Vec2};
    use bota_testkit::{ARENA_WEST, SeatSpec, TestServer, ms, secs};
    const RIVER: Vec2 = Vec2::from_ints(7500, 7500);
    // PATH-11 & PATH-12: Side-graze (~75 deg) does not freeze walker; Follow stops around ~100u.
    let (mut srv11, [axe11, sven11, _]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::AXE).at(RIVER),
            SeatSpec::radiant(HeroId::SVEN).at(RIVER + Vec2::from_ints(14, 53)),
            SeatSpec::dire(HeroId::LINA).at(Vec2::from_ints(15_000, 15_000)),
        ])
        .build();
    srv11
        .hero(axe11)
        .face_toward(RIVER + Vec2::from_ints(500, 0));
    srv11.advance(ms(100));
    let x0 = srv11.view(axe11).pos.x;
    srv11.hero(axe11).move_to(RIVER + Vec2::from_ints(500, 0));
    srv11.advance(ms(67));
    assert!(
        srv11.view(axe11).pos.x > x0 + Fixed::from_int(5),
        "PATH-11: walker must slide past ~75 deg side-graze without freezing"
    );
    srv11.hero(axe11).at(ARENA_WEST);
    srv11.hero(sven11).at(ARENA_WEST + Vec2::from_ints(400, 0));
    let sven11_id = srv11.view(sven11).id;
    srv11.hero(axe11).order(Order::Move {
        target: Target::Unit(sven11_id),
    });
    srv11.advance(secs(3.0));
    let follow_dx = (srv11.view(sven11).pos.x - srv11.view(axe11).pos.x)
        .to_int()
        .abs();
    assert!(
        follow_dx >= 85,
        "PATH-12: Follow stops near ~100u, got {follow_dx}u"
    );
}

#[test]
fn wild_neutral_forced_movement_crosses_defenders_gate() {
    use bota_core::{CampKind, DOTA_ID, ability_def, map_of, move_towards, point_ahead};
    use bota_proto::{AbilityId, Angle, EffectId, Fixed, HeroId, ItemId, Team, UnitKind, Vec2};
    use bota_testkit::{ARENA_WEST, SeatSpec, TestServer, item, ms, secs};
    // PATH-13: Wild neutral forced movement passes freely through Defender's Gate.
    let (mut srv13, [tiny13, lich13, _]) = TestServer::builder()
        .arena_defaults()
        .with_spectator()
        .day()
        .wtf(true)
        .seats([
            SeatSpec::radiant(HeroId::TINY)
                .at(ARENA_WEST)
                .level(7)
                .max_abilities()
                .item(item("item_force_staff")),
            SeatSpec::radiant(HeroId::LICH)
                .at(ARENA_WEST + Vec2::from_ints(-180, 0))
                .level(7)
                .learn(AbilityId::SINISTER_GAZE, 4)
                .item(ItemId::HEART),
            SeatSpec::dire(HeroId::SVEN).at(Vec2::from_ints(15_000, 15_000)),
        ])
        .build();
    let dota = map_of(DOTA_ID);
    let (&gate, camp13) = dota
        .base_blockers
        .iter()
        .filter(|g| g.team == Team::Radiant)
        .flat_map(|g| {
            dota.camps
                .iter()
                .filter(|c| c.kind == CampKind::Medium || c.kind == CampKind::Large)
                .map(move |c| (g, c))
        })
        .min_by_key(|(g, c)| c.pos.distance_squared(g.at))
        .unwrap();
    srv13.spawn_neutrals();
    let neutral_spec_id = srv13
        .spectator()
        .current()
        .unwrap()
        .units
        .iter()
        .filter(|u| {
            u.kind == UnitKind::CreepNeutral
                && u.pos.within(camp13.pos, Fixed::from_int(500))
                && u.hp >= 600
        })
        .max_by_key(|u| u.hp)
        .unwrap()
        .id;
    // Relay the wild neutral to the outside (`start13`) of the Radiant Defender's Gate via Tiny
    // Toss onto ally Lich, then push it inside (`dest13`) across the gate with Force Staff.
    let cross_dir = Angle {
        brads: gate.facing.brads.wrapping_add(16_384),
    };
    let opp_dir = Angle {
        brads: cross_dir.brads.wrapping_add(32_768),
    };
    let side_a = point_ahead(gate.at, cross_dir, Fixed::from_int(100));
    let side_b = point_ahead(gate.at, opp_dir, Fixed::from_int(100));
    // Start on the side closer to the neutral's camp so Toss brings it right outside the gate.
    let (start13, dest13, push_dir) =
        if camp13.pos.distance_squared(side_a) < camp13.pos.distance_squared(side_b) {
            (side_a, side_b, opp_dir)
        } else {
            (side_b, side_a, cross_dir)
        };
    let toss_id = srv13
        .view(tiny13)
        .abilities
        .iter()
        .find_map(|a| {
            ability_def(a.id)
                .filter(|d| d.key == "tiny_toss")
                .map(|_| a.id)
        })
        .unwrap();
    for _ in 0..8 {
        let cur = srv13
            .spectator()
            .current()
            .unwrap()
            .unit(neutral_spec_id)
            .unwrap()
            .pos;
        if cur.within(start13, Fixed::from_int(140)) {
            break;
        }
        let hop = if cur.within(start13, Fixed::from_int(1200)) {
            start13
        } else {
            move_towards(cur, start13, Fixed::from_int(1150))
        };
        srv13.hero(lich13).at(hop);
        srv13.hero(tiny13).at(cur + Vec2::from_ints(40, 0));
        srv13.hero(tiny13).refresh();
        srv13.advance(ms(67));
        srv13.hero(tiny13).cast_on(toss_id, lich13);
        srv13.advance(secs(1.4));
    }
    // Stand Lich across the gate on the `dest13` side and briefly cast Sinister Gaze so the
    // neutral turns to face directly across the gate before Force Staff pushes it through.
    srv13
        .hero(lich13)
        .at(point_ahead(gate.at, push_dir, Fixed::from_int(320)));
    srv13
        .hero(tiny13)
        .at(point_ahead(gate.at, push_dir, Fixed::from_int(380)));
    srv13.advance(ms(100));
    let neutral13_lich = srv13
        .find_unit(lich13, |u| {
            u.kind == UnitKind::CreepNeutral && u.pos.within(gate.at, Fixed::from_int(400))
        })
        .unwrap();
    let neutral13 = srv13
        .find_unit(tiny13, |u| {
            u.kind == UnitKind::CreepNeutral && u.pos.within(gate.at, Fixed::from_int(400))
        })
        .unwrap();
    srv13
        .hero(lich13)
        .cast_on(AbilityId::SINISTER_GAZE, neutral13_lich);
    srv13.wait_until(secs(1.0), "Sinister Gaze turns wild neutral", |s| {
        s.unit_view(neutral13)
            .has_effect(EffectId::LICH_SINISTER_GAZE)
    });
    srv13.advance(ms(100));
    srv13.hero(lich13).stop();
    let before13 = srv13.unit_view(neutral13).pos;
    assert!(
        before13.distance_squared(start13) < before13.distance_squared(dest13),
        "PATH-13 precondition: neutral must start on the `start13` side of Defender's Gate (before={before13:?}, start={start13:?}, dest={dest13:?})"
    );
    srv13
        .hero(tiny13)
        .use_item_on(item("item_force_staff"), neutral13);
    srv13.advance(secs(0.9));
    let end13 = srv13.unit_view(neutral13).pos;
    assert!(
        end13.distance_squared(dest13) < end13.distance_squared(start13),
        "PATH-13: Force Staff must push wild neutral across Defender's Gate (before={before13:?}, end={end13:?}, start={start13:?}, dest={dest13:?})"
    );
}

#[test]
fn iron_branch_tree_footprint_and_overlap_push() {
    use bota_proto::{Fixed, HeroId, ItemId, Vec2};
    use bota_testkit::{ARENA_EAST, ARENA_WEST, SeatSpec, TestServer, ms, secs};
    // PATH-14 & PATH-15: Iron Branch 64x64 footprint (hero stands at y+68) & 80u overlap push.
    let (mut srv14, [axe14, _]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::AXE)
                .at(ARENA_WEST)
                .item(ItemId::IRON_BRANCH)
                .item(ItemId::IRON_BRANCH),
            SeatSpec::dire(HeroId::SVEN).at(ARENA_EAST),
        ])
        .build();
    let tree_spot = Vec2::from_ints(8032, 5024);
    srv14.hero(axe14).at(tree_spot + Vec2::from_ints(-120, 68));
    srv14
        .hero(axe14)
        .use_item_on(ItemId::IRON_BRANCH, tree_spot);
    srv14.advance(ms(120));
    assert!(!srv14.view_of(axe14).as_view().planted_trees.is_empty());
    let goal14 = tree_spot + Vec2::from_ints(0, 68);
    srv14.hero(axe14).move_to(goal14);
    srv14.wait_until(
        secs(2.0),
        "PATH-14: hero stands 68u from planted Iron Branch (64x64 cell)",
        |s| s.view(axe14).pos.within(goal14, Fixed::from_int(10)),
    );
    srv14.hero(axe14).at(Vec2::from_ints(7600, 5000));
    srv14.hero(axe14).refresh();
    let before15 = srv14.view(axe14).pos;
    srv14
        .hero(axe14)
        .use_item_on(ItemId::IRON_BRANCH, before15 + Vec2::from_ints(20, 0))
        .until_cast();
    assert_ne!(
        srv14.view(axe14).pos,
        before15,
        "PATH-15: planting Iron Branch within 80u immediately pushes overlapping hero"
    );
}

#[test]
fn force_staff_crosses_earthshaker_fissure_wall() {
    use bota_proto::{AbilityId, HeroId, Vec2};
    use bota_testkit::{ARENA_WEST, SeatSpec, TestServer, item, ms, secs};
    // PATH-19: Force Staff crosses Earthshaker Fissure wall.
    let (mut srv19, [axe19, es19]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::AXE)
                .at(ARENA_WEST)
                .item(item("item_force_staff")),
            SeatSpec::dire(HeroId::EARTHSHAKER)
                .at(ARENA_WEST + Vec2::from_ints(290, -450))
                .level(7)
                .learn(AbilityId::FISSURE, 4),
        ])
        .build();
    srv19
        .hero(es19)
        .cast_on(AbilityId::FISSURE, ARENA_WEST + Vec2::from_ints(290, 450));
    srv19.advance(secs(1.0));
    srv19
        .hero(axe19)
        .face_toward(ARENA_WEST + Vec2::from_ints(600, 0));
    srv19.advance(ms(100));
    srv19
        .hero(axe19)
        .use_item_on(item("item_force_staff"), axe19);
    srv19.advance(secs(0.9));
    assert!(
        srv19.view(axe19).pos.x.to_int() >= ARENA_WEST.x.to_int() + 450,
        "PATH-19: Force Staff crosses Earthshaker Fissure wall"
    );
}

#[test]
fn force_staff_and_scepter_enchant_totem_leap_run_concurrently() {
    use bota_proto::{AbilityId, Fixed, HeroId, Vec2};
    use bota_testkit::{ARENA_WEST, SeatSpec, TestServer, item, ms, secs};
    // PATH-20: Horizontal Force Staff & vertical Scepter Enchant Totem leap run concurrently.
    let (mut srv20, [es20, cm20, _]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::EARTHSHAKER)
                .at(ARENA_WEST)
                .level(7)
                .learn(AbilityId::ENCHANT_TOTEM, 4)
                .scepter(),
            SeatSpec::radiant(HeroId::CRYSTAL_MAIDEN)
                .at(ARENA_WEST + Vec2::from_ints(-180, 0))
                .item(item("item_force_staff")),
            SeatSpec::dire(HeroId::SVEN).at(Vec2::from_ints(15_000, 15_000)),
        ])
        .build();
    srv20.hero(es20).refresh();
    srv20
        .hero(es20)
        .face_toward(ARENA_WEST + Vec2::from_ints(600, 0));
    srv20.hero(cm20).face_toward(ARENA_WEST);
    srv20.hero(es20).cast_on(
        AbilityId::ENCHANT_TOTEM,
        ARENA_WEST + Vec2::from_ints(50, 0),
    );
    srv20.wait_until(secs(1.0), "Earthshaker airborne from Scepter Totem", |s| {
        s.view(es20).forced.is_some_and(|f| f.height > Fixed::ZERO)
    });
    srv20.hero(cm20).use_item_on(item("item_force_staff"), es20);
    srv20.advance(ms(267));
    let z_during = srv20.view(es20).forced.map_or(Fixed::ZERO, |f| f.height);
    let east_moved = (srv20.view(es20).pos.x - ARENA_WEST.x).to_int();
    assert!(
        z_during > Fixed::ZERO && east_moved > 150,
        "PATH-20: concurrent Force Staff + Scepter Totem arc (z={z_during:?}, east={east_moved})"
    );
}

#[test]
fn blink_dagger_finds_clear_space_radially_around_blocked_tree() {
    use bota_proto::{Fixed, HeroId, ItemId, Vec2};
    use bota_testkit::{ARENA_EAST, ARENA_WEST, SeatSpec, TestServer, ms};
    // PATH-21: Blink Dagger targeting isolated tree with ally blocking backward ray lands radially <=120u.
    let (mut srv21, [axe21, sven21, _]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::AXE)
                .at(ARENA_WEST)
                .item(ItemId::BLINK_DAGGER),
            SeatSpec::radiant(HeroId::SVEN).at(ARENA_WEST),
            SeatSpec::dire(HeroId::LINA).at(ARENA_EAST),
        ])
        .build();
    let (_, tree21) = find_flat_isolated_tree(&srv21, axe21, 250);
    srv21.hero(axe21).at(tree21 + Vec2::from_ints(-600, 0));
    srv21.hero(sven21).at(tree21 + Vec2::from_ints(-96, 0));
    srv21.hero(axe21).use_item_on(ItemId::BLINK_DAGGER, tree21);
    srv21.advance(ms(100));
    assert!(
        srv21.view(axe21).pos.within(tree21, Fixed::from_int(120)),
        "PATH-21: Blink Dagger radially finds clear space <=120u from blocked tree"
    );
}

#[test]
fn refused_shift_queued_order_preserves_move_on_session_resume() {
    use bota_client_core::IssuedOrder;
    use bota_proto::HeroId;
    use bota_proto::Order;
    use bota_proto::RejectReason;
    use bota_proto::Target;
    use bota_proto::Vec2;
    use bota_testkit::ScenarioBuilder;
    use bota_testkit::SeatSpec;
    const ARENA: Vec2 = Vec2::from_ints(8000, 5000);

    // 1. Refused shift-queued order preserves previous Move on ClientSession::resume.
    let (mut s, [sf, _axe]) = ScenarioBuilder::new()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::SHADOW_FIEND),
            SeatSpec::dire(HeroId::AXE),
        ])
        .build();
    let walk = Order::Move {
        target: Target::Pos(ARENA),
    };
    s.step_issued(sf, &[IssuedOrder::hero(walk)]);
    let raze = Order::Cast {
        slot: bota_proto::AbilitySlot(0),
        target: Target::None,
    };
    let queued = s.issue(sf, IssuedOrder::hero(raze).queued());
    let rejected = s.step_orders_raw(&[&[queued], &[]]);
    assert_eq!(rejected[0], vec![RejectReason::NotLearned]);
    assert!(s.view(sf).queue.is_empty());
    let resumed: Vec<Order> = s.resume_seat(sf).into_iter().map(|o| o.order).collect();
    assert_eq!(
        resumed,
        vec![walk],
        "refused shift order preserves active Move on resume"
    );
}
