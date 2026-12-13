//! Movement, pathfinding, body separation, 7.42a movement/TP/disjoint/hull rules,
//! forced motion, turning, orders, shift-queue, and inventory stack movement/merging.

use std::time::Duration;

use dotaoss_client::IssuedOrder;
use dotaoss_core::{
    CampKind, DOTA_ID, ability_def, cell_is_walkable, cell_is_water, facing_gap, map_of,
    move_towards, point_ahead, rules::GRID_CELLS,
};
use dotaoss_proto::{
    AbilityId, AbilitySlot, Angle, ControlKind, DamageKind, Fixed, HERO_ITEM_SLOTS, HeroId,
    Inflictor, ItemId, ItemSlot, Order, RejectReason, StatusFlags, Target, Team, UnitKind, Vec2,
};
use dotaoss_testkit::{
    ARENA_EAST, ARENA_WEST, DurationExt, Seat, SeatHandle, TestServer, arena_east, arena_offset,
    dist, facing_gap_deg, item, offset,
};

const RIVER: Vec2 = Vec2::from_ints(7500, 7500);

fn find_flat_isolated_tree(srv: &TestServer, seat: SeatHandle, clear_radius: i32) -> (usize, Vec2) {
    let statics = srv.session(seat).statics();
    let terrain = statics.terrain();
    let walkable = |p: Vec2| {
        statics
            .cell_of(p)
            .is_some_and(|(cx, cy)| cell_is_walkable(terrain[cy * GRID_CELLS + cx]))
    };
    let tier = |p: Vec2| statics.ground_tier(p);
    let trees = statics.trees();
    trees
        .iter()
        .copied()
        .enumerate()
        .find(|&(_, p)| {
            let (front, behind) = (offset(p, -180, 0), offset(p, 260, 0));
            walkable(front)
                && walkable(behind)
                && walkable(offset(p, 0, 96))
                && walkable(offset(p, 0, -96))
                && walkable(offset(p, 96, 0))
                && tier(front) == tier(behind)
                && trees
                    .iter()
                    .all(|&other| other == p || !other.within(p, Fixed::from_int(clear_radius)))
        })
        .expect("flat isolated standing tree on Dota map")
}

#[test]
fn movement_turning_building_avoidance_flying_separation_and_directional_move() {
    let (mut s, [hero, ww, small_hero]) = TestServer::arena([
        Seat::rad(HeroId::SHADOW_FIEND),
        Seat::rad(HeroId::WINTER_WYVERN)
            .offset(0, 200)
            .level(6)
            .learn(AbilityId::ARCTIC_BURN, 1),
        Seat::rad(HeroId::HOODWINK).offset(0, -200),
    ])
    .build();

    // 1. Directional move walks past named point and does not overflow corner-to-corner.
    let open = Vec2::from_ints(5500, 5500);
    s.hero(hero)
        .at(open)
        .face_toward(offset(open, 300, 300))
        .move_direction(offset(open, 80, 80));
    s.advance(1.2.s());
    assert!(dist(s.view(hero).pos, open) > 250.0);
    s.hero(hero).move_direction(Vec2::from_ints(16_000, 16_000));
    s.advance(150.ms());
    assert!(s.is_alive(hero));

    // 2. Building avoidance: normal Move routes around T1; MoveDirection stops against tower hull.
    let t1 = s.unit_view(s.tower(hero, Team::Radiant, 1, 1)).pos;
    let (west_of_t1, east_of_t1) = (offset(t1, -220, 0), offset(t1, 220, 0));
    s.hero(hero)
        .at(west_of_t1)
        .move_to(east_of_t1)
        .until_arrived();
    s.observe(hero).pos.assert_within(
        east_of_t1,
        dotaoss_testkit::Interval::data(
            "Move arrival inside the hero hull",
            Fixed::ZERO..=s.view(hero).bound,
        ),
    );

    s.hero(hero).at(west_of_t1).move_direction(east_of_t1);
    s.advance(2.s());
    assert!(s.view(hero).pos.x < t1.x);

    // 3. Flying (Arctic Burn) flies straight across obstacles.
    s.hero(ww)
        .at(west_of_t1)
        .cast(AbilityId::ARCTIC_BURN)
        .until_cast()
        .move_to(east_of_t1)
        .until_arrived();
    s.observe(ww).pos.assert_within(
        east_of_t1,
        dotaoss_testkit::Interval::data(
            "Move arrival inside the hero hull",
            Fixed::ZERO..=s.view(ww).bound,
        ),
    );

    // 4. Standard (27/24) vs small-hull heroes (18/8) and overlap separation.
    assert_eq!(
        (s.view(hero).collision, s.view(hero).bound),
        (Fixed::from_int(27), Fixed::from_int(24))
    );
    assert_eq!(
        (s.view(small_hero).collision, s.view(small_hero).bound),
        (Fixed::from_int(18), Fixed::from_int(8))
    );
    let sep_spot = Vec2::from_ints(6000, 6000);
    s.hero(hero).at(sep_spot).move_to(offset(sep_spot, -40, 0));
    s.hero(ww)
        .at(offset(sep_spot, 2, 0))
        .move_to(offset(sep_spot, 40, 0));
    s.advance(400.ms());
    assert!(dist(s.view(hero).pos, s.view(ww).pos) >= 40.0);

    let meepo = s.spawn_created_hero(small_hero, HeroId::MEEPO, false, offset(sep_spot, 0, 300));
    assert_eq!(
        (s.unit_view(meepo).collision, s.unit_view(meepo).bound),
        (Fixed::from_int(18), Fixed::from_int(8))
    );
}

#[test]
fn body_navigation_around_waves_blocking_creeps_and_towers() {
    let (mut s, [rad, _dire]) = TestServer::arena([
        Seat::rad(HeroId::SHADOW_FIEND),
        Seat::dire(HeroId::PUDGE).at(Vec2::from_ints(12_000, 12_000)),
    ])
    .build();

    for i in 0..4 {
        let _ = s.spawn_demo_melee_creep(rad, Team::Radiant, arena_offset(160, -90 + i * 60));
    }
    let dest = arena_east(420);
    s.hero(rad).move_to(dest).until_arrived_within(6.s());
    s.observe(rad).pos.assert_within(
        dest,
        dotaoss_testkit::Interval::data(
            "Move arrival inside the hero hull",
            Fixed::ZERO..=s.view(rad).bound,
        ),
    );

    let dire_t1 = s.tower(rad, Team::Dire, 1, 1);
    let t1_pos = s.unit_view(dire_t1).pos;
    s.hero(rad)
        .at(offset(t1_pos, -900, -900))
        .attack(dire_t1)
        .until_hit_within(10.s());
}

#[test]
fn blink_dagger_clamps_to_1200_and_aether_lens_extends_to_1400() {
    let (mut s, [rad]) = TestServer::arena([Seat::rad(HeroId::SHADOW_FIEND)
        .level(10)
        .item(ItemId::BLINK_DAGGER)])
    .build();
    let mid = Vec2::from_ints(6500, 6500);
    s.hero(rad)
        .at(mid)
        .face_toward(offset(mid, 500, 500))
        .use_item_on(ItemId::BLINK_DAGGER, offset(mid, 2500, 2500))
        .until_cast();
    // Dota 7.42a clamps to the full blink_range. Both axes truncate 1200 / sqrt(2) to Q16.16.
    let diagonal = |range: i32| {
        let raw = i64::from(Fixed::from_int(range).raw);
        let component = Fixed {
            raw: (raw * raw / 2).isqrt() as i32,
        };
        mid + Vec2 {
            x: component,
            y: component,
        }
    };
    assert_eq!(s.view(rad).pos, diagonal(1200));

    s.hero(rad)
        .item(ItemId::AETHER_LENS)
        .refresh_hero(true, true)
        .at(mid)
        .face_toward(offset(mid, 500, 500))
        .use_item_on(ItemId::BLINK_DAGGER, offset(mid, 2500, 2500))
        .until_cast();
    // Aether Lens adds `cast_range_bonus` 200: 1400.
    assert_eq!(s.view(rad).pos, diagonal(1200 + 200));
}

#[test]
fn force_staff_pushes_600_hides_in_fog_and_hurricane_pike_separates_both() {
    let (mut s, [rad, dire]) = TestServer::arena([
        Seat::rad(HeroId::SHADOW_FIEND)
            .level(10)
            .items([ItemId::FORCE_STAFF, ItemId::HURRICANE_PIKE]),
        Seat::dire(HeroId::EARTHSHAKER).at(Vec2::from_ints(12_000, 12_000)),
    ])
    .with_fog()
    .build();

    // Force Staff pushes 600u, projects ForcedView while moving, hidden in fog from enemy.
    s.hero(rad)
        .face_toward(arena_east(500))
        .use_item_on(ItemId::FORCE_STAFF, rad)
        .until_cast();
    assert!(s.view(rad).is_forced_moving());
    assert!(s.view_of(dire).units().all(|u| u.forced.is_none()));
    s.wait_forced_move_end_within(rad, 1.s());
    // `push_length` 600 over `push_time` 0.5 s; only the fixed-point position rounds.
    assert_eq!(s.view(rad).pos, arena_east(600));

    // Hurricane Pike pushes both heroes apart by ~425u.
    s.hero(rad).refresh_hero(true, true).at(ARENA_WEST);
    s.hero(dire).at(arena_east(200));
    let (r0, d0) = (s.view(rad).pos, s.view(dire).pos);
    s.hero(rad)
        .use_item_on(ItemId::HURRICANE_PIKE, dire)
        .until_cast();
    s.wait_forced_move_end_within(rad, 1.s());
    s.wait_forced_move_end_within(dire, 1.s());
    // Hurricane Pike on an enemy pushes both `enemy_length` 425 apart.
    assert_eq!(s.view(rad).pos, offset(r0, -425, 0));
    assert_eq!(s.view(dire).pos, offset(d0, 425, 0));
}

#[test]
fn time_walk_and_waning_rift_aether_lens_land_at_exact_distances() {
    let (mut s, [fv, puck]) = TestServer::arena([
        Seat::rad(HeroId::FACELESS_VOID)
            .level(6)
            .learn(AbilityId::TIME_WALK, 1),
        Seat::rad(HeroId::PUCK)
            .offset(0, 300)
            .level(6)
            .learn(AbilityId::WANING_RIFT, 4)
            .item(ItemId::AETHER_LENS),
    ])
    .build();
    let fv_dest = arena_east(400);
    s.hero(fv)
        .face_toward(fv_dest)
        .cast_on(AbilityId::TIME_WALK, fv_dest);
    s.wait_until(1.s(), "Time Walk lands at 400u", |s| {
        dist(s.view(fv).pos, fv_dest) <= 20.0 && !s.view(fv).is_forced_moving()
    });
    let pk_dest = arena_offset(500, 300);
    s.hero(puck)
        .face_toward(pk_dest)
        .cast_on(AbilityId::WANING_RIFT, pk_dest)
        .until_cast();
    s.observe(puck).pos.assert_eq(pk_dest);
}

#[test]
fn hero_initial_spawn_facing_is_45_radiant_and_225_dire() {
    let (s, [rad, dire]) = TestServer::fountain_duel(HeroId::PUDGE, HeroId::SHADOW_FIEND);
    // 65536 brads to the turn: 45 degrees is 8192 brads and 225 degrees 40960, both exact.
    let brads_of = |deg: u32| u16::try_from(deg * 65_536 / 360).expect("under a full turn");
    assert_eq!(
        s.view(rad).facing.brads,
        brads_of(45),
        "Radiant faces 45 deg"
    );
    assert_eq!(
        s.view(dire).facing.brads,
        brads_of(225),
        "Dire faces 225 deg"
    );
}

#[test]
fn tp_scroll_charge_spend_force_staff_preservation_and_multi_tp_escalation() {
    let (mut s, [rad, ally, _dire]) = TestServer::arena([
        Seat::rad(HeroId::PUDGE)
            .items([ItemId::TOWN_PORTAL_SCROLL, ItemId::TOWN_PORTAL_SCROLL])
            .refresh(),
        Seat::rad(HeroId::SVEN)
            .offset(0, 200)
            .item(ItemId::FORCE_STAFF)
            .refresh(),
        Seat::dire(HeroId::SHADOW_FIEND).east(1000),
    ])
    .build();
    let t1_pos = s.unit_view(s.tower(rad, Team::Radiant, 1, 1)).pos;

    // 1. Scroll stays charged while channeling, Force Staff preserves channel, finishes in ~3s & spends 1 charge.
    let charges0 = s.view(rad).item_charges(ItemId::TOWN_PORTAL_SCROLL);
    let t_tp1 = s.game_time();
    s.hero(rad).order(Order::Use {
        slot: ItemSlot::TOWN_PORTAL,
        target: Target::Pos(t1_pos),
    });
    s.wait_for_status(rad, StatusFlags::CHANNELLING, 0.6.s());
    assert_eq!(
        s.view(rad).item_charges(ItemId::TOWN_PORTAL_SCROLL),
        charges0
    );
    s.hero(ally)
        .use_item_on(ItemId::FORCE_STAFF, rad)
        .until_cast();
    s.advance(150.ms());
    s.expect_status(rad, StatusFlags::CHANNELLING);
    s.wait_for_status_end(rad, StatusFlags::CHANNELLING, 4.s());
    let tp1_dur = s.game_time() - t_tp1;
    assert!(
        (2.8.s()..=3.6.s()).contains(&tp1_dur),
        "1st TP ~3s ({tp1_dur:?})"
    );
    assert_eq!(
        s.view(rad).item_charges(ItemId::TOWN_PORTAL_SCROLL),
        charges0 - 1
    );

    // 2. Second ally TP to same T1 within 25s escalates to ~5.0s.
    let t_tp2 = s.game_time();
    s.hero(ally).order(Order::Use {
        slot: ItemSlot::TOWN_PORTAL,
        target: Target::Pos(t1_pos),
    });
    s.wait_for_status(ally, StatusFlags::CHANNELLING, 0.6.s());
    s.wait_for_status_end(ally, StatusFlags::CHANNELLING, 6.s());
    let tp2_dur = s.game_time() - t_tp2;
    assert!(
        (4.7.s()..=5.6.s()).contains(&tp2_dur),
        "2nd TP ~5s ({tp2_dur:?})"
    );
}

#[test]
fn meat_hook_landing_blink_disjoint_and_scepter_storm_hammer_carry() {
    let (mut s, [pudge, sven, sf]) = TestServer::arena([
        Seat::rad(HeroId::PUDGE)
            .level(7)
            .learn(AbilityId::MEAT_HOOK, 4)
            .item(ItemId::BLINK_DAGGER),
        Seat::rad(HeroId::SVEN)
            .offset(0, 300)
            .level(7)
            .learn(AbilityId::STORM_BOLT, 4)
            .scepter(),
        Seat::dire(HeroId::SHADOW_FIEND)
            .east(500)
            .level(20)
            .item(ItemId::BLINK_DAGGER),
    ])
    .build();

    // 1. Pudge Meat Hook lands victim ~50u in front of Pudge.
    s.hero(pudge)
        .face_toward(arena_east(500))
        .cast_on(AbilityId::MEAT_HOOK, arena_east(500))
        .until_hit();
    s.wait_until(1.5.s(), "Hook pulls victim in front of Pudge", |s| {
        dist(s.view(pudge).pos, s.view(sf).pos) <= 95.0
    });

    // 2. Blink disjoints ranged auto-attack projectile.
    s.hero(sf).at(arena_east(450));
    s.hero(pudge).at(ARENA_WEST).face_toward(arena_east(-500));
    let log = s.measure(sf, |s| {
        s.hero(sf).attack(pudge).until_launched();
        s.hero(pudge)
            .use_item_on(ItemId::BLINK_DAGGER, arena_east(-700))
            .until_cast();
        s.advance(1.s());
    });
    log.damaged(pudge).by_attack().assert_none();

    // 3. Scepter Storm Hammer carries Sven to target's melee reach.
    s.hero(sf).at(arena_east(500));
    s.hero(sven)
        .at(ARENA_WEST)
        .face_toward(arena_east(500))
        .cast_on(AbilityId::STORM_BOLT, sf)
        .until_hit();
    assert!(dist(s.view(sven).pos, s.view(sf).pos) <= 170.0);
}

#[test]
fn turning_rates_no_snap_io_no_turn_kez_parry_and_ward_turn_behavior() {
    let (mut s, [jug, io, veno, foe]) = TestServer::arena([
        Seat::rad(HeroId::JUGGERNAUT).item(ItemId::OBSERVER_WARD),
        Seat::rad(HeroId::WISP)
            .offset(0, 300)
            .item(ItemId::BLINK_DAGGER),
        Seat::rad(HeroId::VENOMANCER)
            .offset(0, -300)
            .level(7)
            .learn(AbilityId::PLAGUE_WARD, 4),
        Seat::dire(HeroId::PUDGE).east(-120),
    ])
    .build();

    // 1. Alternating Move / Stop orders never snap Juggernaut's facing.
    s.hero(jug).face_toward(arena_east(400));
    let mut prev = s.view(jug).facing;
    for i in 0..8 {
        let dir = arena_east(if i % 2 == 0 { -400 } else { 400 });
        s.hero(jug).move_to(dir);
        let cur = s.view(jug).facing;
        let step_deg = f64::from(facing_gap(cur, prev)) * 360.0 / 65_536.0;
        assert!(step_deg < 35.0, "facing snapped {step_deg:.1} deg");
        prev = cur;
        s.hero(jug).stop();
    }

    // 2. Rooted hero still turns around to place an Observer Ward behind it.
    let ward_origin = Vec2::from_ints(6000, 6000);
    s.hero(jug)
        .at(ward_origin)
        .face_toward(offset(ward_origin, 400, 0));
    s.hero(foe).control(jug, ControlKind::Root, 2.s());
    let behind = offset(ward_origin, -250, 0);
    s.hero(jug).use_item_on(ItemId::OBSERVER_WARD, behind);
    s.wait_spawn_within(jug, 2.s(), "rooted hero places ward behind it", |u| {
        u.kind == UnitKind::Ward && dist(u.pos, behind) < 50.0
    });

    // 3. Io blinks behind instantaneously without turning.
    let io_pos = s.view(io).pos;
    s.hero(io).face_toward(offset(io_pos, 400, 0));
    let t0 = s.game_time();
    s.hero(io)
        .use_item_on(ItemId::BLINK_DAGGER, offset(io_pos, -600, 0))
        .until_cast();
    assert!(s.game_time() - t0 <= 50.ms());

    // 4. Plague Ward turns toward its target while attacking.
    let v_pos = s.view(veno).pos;
    s.hero(foe).at(offset(v_pos, 200, 0));
    s.hero(veno)
        .cast_on(AbilityId::PLAGUE_WARD, offset(v_pos, 100, 0))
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
        ) < 30.0
    );
}

#[test]
fn orders_fog_refusal_attack_move_hold_stop_follow_and_deny_thresholds() {
    let (mut s, [rad, ally, dire]) = TestServer::arena([
        Seat::rad(HeroId::SHADOW_FIEND),
        Seat::rad(HeroId::SVEN).east(150),
        Seat::dire(HeroId::PUDGE).east(500),
    ])
    .build();

    // 1. Deny thresholds: allied creep >=50% refused, <50% accepted; allied ward at full HP; allied hero never.
    let ally_creep = s.spawn_demo_melee_creep(rad, Team::Radiant, arena_east(200));
    s.measure(rad, |s| {
        s.hero(rad).attack(ally_creep);
        s.advance(0.8.s());
    })
    .damaged(ally_creep)
    .assert_none();

    s.hero(rad).damage_on(ally_creep, 350, DamageKind::Pure);
    s.measure(rad, |s| {
        s.hero(rad).attack(ally_creep).until_hit();
    })
    .damaged(ally_creep)
    .assert_any();

    let ward_spot = Vec2::from_ints(6000, 6000);
    s.hero(rad)
        .at(offset(ward_spot, -120, 0))
        .item(ItemId::OBSERVER_WARD)
        .use_item_on(ItemId::OBSERVER_WARD, ward_spot);
    let ward = s.wait_spawn_within(rad, 2.s(), "allied ward placed", |u| {
        u.kind == UnitKind::Ward
    });
    s.measure(rad, |s| {
        s.hero(rad).attack(ward).until_hit();
    })
    .damaged(ward)
    .assert_any();
    s.hero(rad).at(ARENA_WEST);

    s.hero(ally).set_pools(1, 0);
    s.measure(rad, |s| {
        s.hero(rad).attack(ally);
        s.advance(0.8.s());
    })
    .damaged(ally)
    .assert_none();

    // 2. Hold stays put; AttackMove engages Dire along the way.
    s.hero(rad).at(ARENA_WEST).hold();
    s.hero(dire).at(arena_east(900));
    s.advance(0.6.s());
    assert_eq!(s.view(rad).pos, ARENA_WEST);

    s.measure(rad, |s| {
        s.hero(rad).order(Order::Attack {
            target: Target::Pos(arena_east(1200)),
        });
        s.wait_for_damage_on(rad, dire, 5.s());
    })
    .damaged(dire)
    .assert_any();

    // 3. Off-map coordinates clamped cleanly; dead hero refuses body orders.
    s.hero(rad)
        .try_move_to(Vec2::from_ints(25_000, 25_000))
        .expect_accepted();
    s.hero(rad)
        .suicide()
        .try_move_to(ARENA_WEST)
        .expect_rejected(RejectReason::HeroDead);
}

#[test]
fn shift_queue_chains_walks_casts_runs_with_courier_and_waits_out_disables() {
    let (mut s, [sf, foe]) = TestServer::arena([
        Seat::rad(HeroId::SHADOW_FIEND)
            .level(6)
            .learn(AbilityId::RAZE_NEAR, 1),
        Seat::dire(HeroId::PUDGE).east(600),
    ])
    .build();

    let q0 = Vec2::from_ints(6000, 6000);
    let (p1, p2, p3) = (
        offset(q0, 200, 200),
        offset(q0, 400, 400),
        offset(q0, 400, 400),
    );
    s.hero(sf).at(q0);
    let mark = s.checkpoint();
    s.hero(sf).move_to(p1);
    s.hero(sf).order_queued(Order::Move {
        target: Target::Pos(p2),
    });
    assert!(!s.view(sf).queue.is_empty());
    s.hero(sf).move_to(p1);
    assert!(s.view(sf).queue.is_empty());

    // Queued Shadowraze commits only after reaching p1.
    s.hero(sf).order_queued(Order::Cast {
        slot: AbilitySlot(0),
        target: Target::None,
    });
    s.wait_until(3.s(), "queued Shadowraze commits after walk", |s| {
        s.events_for(sf)
            .since(mark)
            .casts()
            .ability(AbilityId::RAZE_NEAR)
            .any()
    });
    s.observe(sf).pos.assert_eq(p1);

    // Queued walk waits out a Stun that interrupted a cast.
    s.hero(sf)
        .refresh_hero(true, true)
        .cast(AbilityId::RAZE_NEAR);
    s.hero(sf).order_queued(Order::Move {
        target: Target::Pos(p3),
    });
    s.hero(foe).stun(sf, 0.8.s());
    s.wait_within_timeout(sf, p3, 30, 3.5.s());

    // Hero and courier accept simultaneous orders in one frame.
    let courier = s.courier_unit(sf);
    let (c0, h0) = (s.unit_view(courier).pos, s.view(sf).pos);
    s.step_issued(
        sf,
        &[
            IssuedOrder::hero(Order::Move {
                target: Target::Pos(offset(h0, 150, 0)),
            }),
            IssuedOrder::courier(
                courier.id(),
                Order::Move {
                    target: Target::Pos(offset(c0, 150, 0)),
                },
            ),
        ],
    );
    s.advance(500.ms());
    assert!(dist(s.view(sf).pos, h0) > 50.0 && dist(s.unit_view(courier).pos, c0) > 50.0);
}

#[test]
fn inventory_stack_merging_backpack_6s_mute_grace_and_stash_roundtrip() {
    let (mut s, [hero]) = TestServer::arena([Seat::rad(HeroId::SHADOW_FIEND).gold(5000)]).build();
    let shop = offset(s.fountain_pos(Team::Radiant), 150, 150);
    s.hero(hero).at(shop);

    // 1. First-entry grace avoids 6s mute; away from shop after grace, 6s mute applies and expires.
    let mango = item("item_enchanted_mango");
    s.hero(hero)
        .buy(mango)
        .move_item(ItemSlot(0), ItemSlot(6))
        .move_item(ItemSlot(6), ItemSlot(0));
    assert_eq!(s.view(hero).item_mute(mango), Duration::ZERO);

    s.hero(hero)
        .at(ARENA_WEST)
        .move_item(ItemSlot(0), ItemSlot(6));
    s.advance(6.s());
    s.hero(hero).move_item(ItemSlot(6), ItemSlot(0));
    assert!(s.view(hero).item_mute(mango) > Duration::ZERO);
    s.advance(6.2.s());
    assert_eq!(s.view(hero).item_mute(mango), Duration::ZERO);

    // 2. Stash round-trip at shop conserves item; away from shop stash swap is refused.
    let stash0 = ItemSlot(HERO_ITEM_SLOTS as u8);
    s.hero(hero).at(shop).move_item(ItemSlot(0), stash0);
    assert!(s.view(hero).items[0].is_none() && s.player(hero).stash_slot(0).is_some());

    s.hero(hero)
        .at(ARENA_WEST)
        .try_order(Order::Swap {
            from: stash0,
            to: ItemSlot(0),
        })
        .expect_rejected(RejectReason::NotAtShop);

    s.hero(hero).at(shop).move_item(stash0, ItemSlot(0));
    assert_eq!(s.view(hero).items[0].unwrap().id, mango);
}

#[test]
fn wandering_waters_downstream_grants_move_speed_bonus() {
    let (mut s, [axe, _]) = TestServer::arena_duel(HeroId::AXE, HeroId::SVEN);
    let base_ms = s.view(axe).move_speed;
    let statics = s.session(axe).statics().clone();
    let terrain = statics.terrain();
    let streams = dotaoss_core::map_of(dotaoss_proto::MapId(0)).water_streams;
    let spot = (0..GRID_CELLS)
        .flat_map(|cy| (0..GRID_CELLS).map(move |cx| (cx, cy)))
        .find_map(|(cx, cy)| {
            let p = Vec2::from_ints(cx as i32 * 64 + 32, cy as i32 * 64 + 32);
            let in_stream = (p.x.to_int() < 3500 && p.y.to_int() > 11_000)
                || (p.x.to_int() > 14_500 && p.y.to_int() < 6500);
            let cell = terrain[cy * GRID_CELLS + cx];
            // Dota's Wandering Waters flow only inside a stream's tube, not on every river cell.
            let flows = dotaoss_core::stream_dir(streams, p, cell_is_water(cell)).is_some();
            (in_stream && cell_is_walkable(cell) && flows).then_some(p)
        })
        .expect("walkable side-lane water cell in a stream");
    s.hero(axe).at(spot);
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
        s.hero(axe).face_toward(offset(spot, dx, dy));
        s.advance(100.ms());
        max_ms = max_ms.max(s.view(axe).move_speed);
    }
    assert!(max_ms >= base_ms + Fixed::from_int(50));
}

#[test]
fn hero_turn_rate_angular_acceleration_curve() {
    let (mut s, [axe, _]) = TestServer::arena_duel(HeroId::AXE, HeroId::SVEN);
    let start = s.view(axe).pos;
    s.hero(axe).face_toward(offset(start, 500, 0));
    s.advance(100.ms());
    let f_rest = s.view(axe).facing;
    s.hero(axe).move_to(offset(start, -600, 0));
    let f0 = s.view(axe).facing;
    s.advance(33.ms());
    let f1 = s.view(axe).facing;
    s.advance(33.ms());
    let f2 = s.view(axe).facing;
    assert_eq!(
        (
            facing_gap(f0, f_rest),
            facing_gap(f1, f0),
            facing_gap(f2, f1)
        ),
        (2696, 3932, 3932),
        "turn accel curve"
    );
}

#[test]
fn flying_unit_under_shodo_sai_parry_keeps_locked_facing() {
    let (mut s, [rubick, bat, kez]) = TestServer::arena([
        Seat::rad(HeroId::RUBICK)
            .level(18)
            .max_abilities()
            .scepter()
            .refresh(),
        Seat::dire(HeroId::BATRIDER)
            .at(ARENA_EAST)
            .level(7)
            .learn(AbilityId::FIREFLY, 4)
            .refresh(),
        Seat::dire(HeroId::KEZ)
            .east(400)
            .level(7)
            .max_abilities()
            .refresh(),
    ])
    .build();
    s.hero(bat).cast(AbilityId::FIREFLY).until_cast();
    s.hero(rubick).cast_on(AbilityId::SPELL_STEAL, bat);
    s.wait_until(2.s(), "Rubick steals Firefly", |s| {
        s.view(rubick).ability_level(AbilityId::FIREFLY).is_some()
    });
    s.hero(kez).cast(AbilityId::SWITCH_DISCIPLINE).until_cast();
    let kez_pos = s.view(kez).pos;
    s.hero(kez)
        .cast_on(AbilityId::SHODO_SAI, offset(kez_pos, 300, 0))
        .until_cast();
    s.hero(rubick)
        .refresh()
        .cast_on(AbilityId::SPELL_STEAL, kez);
    s.wait_until(2.s(), "Rubick steals Shodo Sai alongside Firefly", |s| {
        s.view(rubick).ability_level(AbilityId::SHODO_SAI).is_some()
            && s.view(rubick).ability_level(AbilityId::FIREFLY).is_some()
    });
    s.hero(rubick).cast(AbilityId::FIREFLY);
    s.wait_for_status(rubick, StatusFlags::FLYING_MOVEMENT, 1.s());
    let rp = s.view(rubick).pos;
    s.hero(rubick)
        .cast_on(AbilityId::SHODO_SAI, offset(rp, 300, 0))
        .until_cast();
    let locked_facing = s.view(rubick).facing;
    s.hero(rubick).move_to(offset(rp, -400, 0));
    s.advance(200.ms());
    assert_eq!(s.view(rubick).facing, locked_facing);
}

#[test]
fn patrol_oscillates_and_engages_enemies_along_path() {
    let (mut s, [axe, sven]) = TestServer::arena([
        Seat::rad(HeroId::AXE),
        Seat::dire(HeroId::SVEN).at(Vec2::from_ints(15_000, 15_000)),
    ])
    .build();
    let start = s.view(axe).pos;
    let wp = offset(start, 300, 0);
    s.hero(axe).order(Order::Patrol { to: wp });
    s.wait_within_timeout(axe, wp, 40, 4.s());
    s.wait_within_timeout(axe, start, 40, 4.s());
    s.hero(sven).at(offset(start, 150, 0));
    s.wait_for_damage_on(axe, sven, 2.5.s());
}

#[test]
fn side_graze_slides_past_unit_and_follow_stops_around_100u() {
    let (mut s, [axe, sven, _]) = TestServer::arena([
        Seat::rad(HeroId::AXE)
            .at(RIVER)
            .facing(offset(RIVER, 500, 0)),
        Seat::rad(HeroId::SVEN).at(offset(RIVER, 14, 53)),
        Seat::dire(HeroId::LINA).at(Vec2::from_ints(15_000, 15_000)),
    ])
    .build();
    let x0 = s.view(axe).pos.x;
    s.hero(axe).move_to(offset(RIVER, 500, 0));
    s.advance(67.ms());
    assert!(s.view(axe).pos.x > x0 + Fixed::from_int(5));

    s.hero(axe).at(ARENA_WEST);
    s.hero(sven).at(arena_east(400));
    let sven_id = s.view(sven).id;
    s.hero(axe).order(Order::Move {
        target: Target::Unit(sven_id),
    });
    s.advance(3.s());
    assert!((s.view(sven).pos.x - s.view(axe).pos.x).to_int().abs() >= 85);
}

#[test]
fn wild_neutral_forced_movement_crosses_defenders_gate() {
    let (mut s, [tiny, lich, _]) = TestServer::arena([
        Seat::rad(HeroId::TINY)
            .level(7)
            .max_abilities()
            .item(ItemId::FORCE_STAFF),
        Seat::rad(HeroId::LICH)
            .east(-180)
            .level(7)
            .learn(AbilityId::SINISTER_GAZE, 4)
            .item(ItemId::HEART),
        Seat::dire(HeroId::SVEN).at(Vec2::from_ints(15_000, 15_000)),
    ])
    .with_spectator()
    .day()
    .wtf(true)
    .build();
    let dota = map_of(DOTA_ID);
    let (&gate, camp) = dota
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
    s.spawn_neutrals();
    let neutral_spec_id = s
        .full_view()
        .units()
        .filter(|u| {
            u.kind == UnitKind::CreepNeutral
                && u.pos.within(camp.pos, Fixed::from_int(500))
                && u.hp >= 600
        })
        .max_by_key(|u| u.hp)
        .unwrap()
        .id;
    let cross_dir = Angle {
        brads: gate.facing.brads.wrapping_add(16_384),
    };
    let opp_dir = Angle {
        brads: cross_dir.brads.wrapping_add(32_768),
    };
    let (side_a, side_b) = (
        point_ahead(gate.at, cross_dir, Fixed::from_int(100)),
        point_ahead(gate.at, opp_dir, Fixed::from_int(100)),
    );
    let (start, dest, push_dir) =
        if camp.pos.distance_squared(side_a) < camp.pos.distance_squared(side_b) {
            (side_a, side_b, opp_dir)
        } else {
            (side_b, side_a, cross_dir)
        };
    let toss_id = s
        .view(tiny)
        .abilities
        .iter()
        .find(|a| ability_def(a.id).is_some_and(|d| d.key == "tiny_toss"))
        .unwrap()
        .id;
    for _ in 0..8 {
        let cur = s.full_view().unit(neutral_spec_id).unwrap().pos;
        if cur.within(start, Fixed::from_int(140)) {
            break;
        }
        let hop = if cur.within(start, Fixed::from_int(1200)) {
            start
        } else {
            move_towards(cur, start, Fixed::from_int(1150))
        };
        s.hero(lich).at(hop);
        s.hero(tiny).at(offset(cur, 40, 0)).refresh();
        s.advance(67.ms());
        s.hero(tiny).cast_on(toss_id, lich);
        s.advance(1.4.s());
    }
    s.hero(lich)
        .at(point_ahead(gate.at, push_dir, Fixed::from_int(320)));
    s.hero(tiny)
        .at(point_ahead(gate.at, push_dir, Fixed::from_int(380)));
    s.advance(100.ms());
    let neutral_lich = s.require_unit(lich, |u| {
        u.kind == UnitKind::CreepNeutral && u.pos.within(gate.at, Fixed::from_int(400))
    });
    let neutral_tiny = s.require_unit(tiny, |u| {
        u.kind == UnitKind::CreepNeutral && u.pos.within(gate.at, Fixed::from_int(400))
    });
    s.hero(lich)
        .cast_on(AbilityId::SINISTER_GAZE, neutral_lich)
        .until_effect(neutral_tiny, dotaoss_proto::EffectId::LICH_SINISTER_GAZE);
    s.advance(100.ms());
    s.hero(lich).stop();
    let before = s.unit_view(neutral_tiny).pos;
    assert!(before.distance_squared(start) < before.distance_squared(dest));
    s.hero(tiny).use_item_on(ItemId::FORCE_STAFF, neutral_tiny);
    s.advance(0.9.s());
    let end = s.unit_view(neutral_tiny).pos;
    assert!(end.distance_squared(dest) < end.distance_squared(start));
}

#[test]
fn iron_branch_tree_footprint_and_overlap_push() {
    let (mut s, [axe, _]) = TestServer::arena([
        Seat::rad(HeroId::AXE).items([ItemId::IRON_BRANCH; 2]),
        Seat::dire(HeroId::SVEN).at(ARENA_EAST),
    ])
    .build();
    let tree_spot = arena_offset(32, 24);
    s.hero(axe)
        .at(offset(tree_spot, -120, 68))
        .use_item_on(ItemId::IRON_BRANCH, tree_spot)
        .until_cast();
    assert!(!s.view_of(axe).as_view().planted_trees.is_empty());
    let goal = offset(tree_spot, 0, 68);
    s.hero(axe).move_to(goal);
    s.wait_within_timeout(axe, goal, 10, 2.s());

    s.hero(axe).at(arena_offset(-400, 0)).refresh();
    let before = s.view(axe).pos;
    s.hero(axe)
        .use_item_on(ItemId::IRON_BRANCH, offset(before, 20, 0))
        .until_cast();
    assert_ne!(s.view(axe).pos, before);
}

#[test]
fn force_staff_crosses_earthshaker_fissure_wall() {
    let (mut s, [axe, es]) = TestServer::arena([
        Seat::rad(HeroId::AXE).item(ItemId::FORCE_STAFF),
        Seat::dire(HeroId::EARTHSHAKER)
            .offset(260, -400)
            .level(7)
            .learn(AbilityId::FISSURE, 4),
    ])
    .build();
    s.hero(es)
        .face_toward(arena_offset(260, 400))
        .cast_on(AbilityId::FISSURE, arena_offset(260, 400))
        .until_cast();
    s.wait_for_status_end(axe, StatusFlags::STUNNED, 2.5.s());
    s.hero(axe)
        .face_toward(arena_east(500))
        .use_item_on(ItemId::FORCE_STAFF, axe)
        .until_cast();
    s.wait_forced_move_end_within(axe, 1.s());
    assert!(s.view(axe).pos.x.to_int() >= ARENA_WEST.x.to_int() + 450);
    // `push_length` 600 over `push_time` 0.5 s, the Fissure wall no obstacle to it.
    assert_eq!(
        s.view(axe).pos,
        arena_east(600),
        "Force Staff crosses Fissure"
    );
}

#[test]
fn force_staff_and_scepter_enchant_totem_leap_run_concurrently() {
    let (mut s, [es, cm, _]) = TestServer::arena([
        Seat::rad(HeroId::EARTHSHAKER)
            .level(7)
            .learn(AbilityId::ENCHANT_TOTEM, 4)
            .scepter()
            .refresh()
            .facing(arena_east(600)),
        Seat::rad(HeroId::CRYSTAL_MAIDEN)
            .east(-180)
            .item(ItemId::FORCE_STAFF)
            .facing(ARENA_WEST),
        Seat::dire(HeroId::SVEN).at(Vec2::from_ints(15_000, 15_000)),
    ])
    .build();
    s.hero(es).cast_on(AbilityId::ENCHANT_TOTEM, arena_east(50));
    s.wait_until(1.s(), "Earthshaker airborne from Scepter Totem", |s| {
        s.view(es).forced.is_some_and(|f| f.height > Fixed::ZERO)
    });
    s.hero(cm).use_item_on(ItemId::FORCE_STAFF, es);
    s.advance(267.ms());
    let z_during = s.view(es).forced.map_or(Fixed::ZERO, |f| f.height);
    let east_moved = (s.view(es).pos.x - ARENA_WEST.x).to_int();
    assert!(z_during > Fixed::ZERO && east_moved > 150);
}

#[test]
fn blink_dagger_finds_clear_space_radially_around_blocked_tree() {
    let (mut s, [axe, sven, _]) = TestServer::arena([
        Seat::rad(HeroId::AXE).item(ItemId::BLINK_DAGGER),
        Seat::rad(HeroId::SVEN).at(ARENA_WEST),
        Seat::dire(HeroId::LINA).at(ARENA_EAST),
    ])
    .build();
    let (_, tree) = find_flat_isolated_tree(&s, axe, 250);
    s.hero(axe).at(offset(tree, -600, 0));
    s.hero(sven).at(offset(tree, -96, 0));
    s.hero(axe)
        .use_item_on(ItemId::BLINK_DAGGER, tree)
        .until_cast();
    s.observe(axe).pos.assert_within(
        tree,
        dotaoss_testkit::Interval::data(
            "tree footprint plus hero hull, rounded up to a walk cell",
            Fixed::ZERO
                ..=Fixed::from_int(
                    dotaoss_core::rules::TREE_RADIUS + dotaoss_core::rules::WALK_CELL_SIZE,
                ) + s.view(axe).collision,
        ),
    );
}

#[test]
fn refused_shift_queued_order_preserves_move_on_session_resume() {
    let (mut s, [sf, _axe]) = TestServer::arena_duel(HeroId::SHADOW_FIEND, HeroId::AXE);
    let walk = Order::Move {
        target: Target::Pos(ARENA_WEST),
    };
    s.step_issued(sf, &[IssuedOrder::hero(walk)]);
    let raze = Order::Cast {
        slot: AbilitySlot(0),
        target: Target::None,
    };
    let queued = s.issue(sf, IssuedOrder::hero(raze).queued());
    let rejected = s.step_orders_raw(&[&[queued], &[]]);
    assert_eq!(rejected[0], vec![RejectReason::NotLearned]);
    assert!(s.view(sf).queue.is_empty());
    let resumed: Vec<Order> = s.resume_seat(sf).into_iter().map(|o| o.order).collect();
    assert_eq!(resumed, vec![walk]);
}
