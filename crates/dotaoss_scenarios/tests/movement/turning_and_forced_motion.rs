//! Turn rates, initial facing, Force Staff, Hurricane Pike, leaps, fissure crossing, forced relocation, and TP landing.

use dotaoss_scenarios::Build as _;
use dotaoss_scenarios::ServerKits as _;
use std::time::Duration;

use dotaoss_core::CampKind;
use dotaoss_core::DOTA_ID;
use dotaoss_core::ability_def;
use dotaoss_core::facing_gap;
use dotaoss_core::map_of;
use dotaoss_core::move_towards;
use dotaoss_core::point_ahead;
use dotaoss_proto::AbilityId;
use dotaoss_proto::Angle;
use dotaoss_proto::ControlKind;
use dotaoss_proto::Fixed;
use dotaoss_proto::HeroId;
use dotaoss_proto::Inflictor;
use dotaoss_proto::ItemId;
use dotaoss_proto::ItemSlot;
use dotaoss_proto::Order;
use dotaoss_proto::StatusFlags;
use dotaoss_proto::Target;
use dotaoss_proto::Team;
use dotaoss_proto::UnitKind;
use dotaoss_proto::Vec2;
use dotaoss_scenarios::helpers::ab_key as ab;
use dotaoss_scenarios::helpers::hero_key as hero;
use dotaoss_testkit::ARENA_EAST;
use dotaoss_testkit::ARENA_WEST;
use dotaoss_testkit::DurationExt;
use dotaoss_testkit::Interval;
use dotaoss_testkit::Seat;
use dotaoss_testkit::TestServer;
use dotaoss_testkit::arena_east;
use dotaoss_testkit::arena_offset;
use dotaoss_testkit::dist;
use dotaoss_testkit::facing_gap_deg;
use dotaoss_testkit::offset;

/// Forced relocation (Kunkka X Marks Return / Disruptor Glimpse) must cancel active move orders.
///
/// - Dota `7.42a`: Returning a moving hero via X Marks the Spot (or Glimpse) stops their move
///   order so they remain at the mark position (~(8289, 5006)).
/// - `DotaOSS`: `commit_relocation` only calls `cancel_action` when `is_channelling`, leaving
///   `UnitOrder::Move` active so the victim walks across the map immediately after return.
/// - Root cause: `crates/dotaoss_server/src/game/systems/forced.rs:74-79`.
/// - Bug class: Forced relocation order cancellation.
#[test]
fn dotaoss_bug_forced_relocation_does_not_cancel_move_order() {
    let (mut s, [kunkka, axe]) = TestServer::arena([
        Seat::rad(hero("npc_dota_hero_kunkka"))
            .at(ARENA_WEST)
            .level(18)
            .learn(ab("kunkka_x_marks_the_spot"), 4)
            .disarmed(),
        Seat::dire(hero("npc_dota_hero_axe"))
            .east(300)
            .level(18)
            .disarmed(),
    ])
    .passive()
    .build();

    s.advance(0.2.s());
    s.hero(kunkka).cast_on(ab("kunkka_x_marks_the_spot"), axe);
    s.advance(0.6.s());
    s.hero(axe).move_to(arena_east(950));
    s.advance(3.5.s());

    s.observe(axe).pos.assert_eq(arena_east(300));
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

    // 3. Scepter Storm Hammer, alt-cast, carries Sven to target's melee reach.
    s.hero(sf).at(arena_east(500));
    s.hero(sven)
        .toggle_auto(AbilityId::STORM_BOLT)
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
fn a_stun_holds_up_the_turn_a_stop_left_and_does_not_end_it() {
    // A Force Staff pushes 600 units the way its target faces.
    let push_after = |stun: Option<Duration>, wait: Duration, came_round: bool| {
        let (mut s, [pudge, ally, foe]) = TestServer::arena([
            Seat::rad(HeroId::PUDGE).facing(arena_east(600)),
            Seat::rad(HeroId::LINA)
                .offset(0, 300)
                .item(ItemId::FORCE_STAFF),
            Seat::dire(HeroId::LINA).east(1500),
        ])
        .passive()
        .build();
        s.hero(ally).face_toward(ARENA_WEST);
        s.advance(500.ms());
        s.hero(pudge).move_to(arena_east(-600));
        s.advance(34.ms());
        s.hero(pudge).stop();
        if let Some(stun) = stun {
            s.hero(foe).control(pudge, ControlKind::Stun, stun);
        }
        s.advance(wait);
        s.hero(ally)
            .use_item_on(ItemId::FORCE_STAFF, pudge)
            .until_cast();
        s.advance(700.ms());
        let west = arena_east(-600);
        if came_round {
            s.observe(pudge).pos.assert_within(
                west,
                Interval::data("pushed west", Fixed::ZERO..=Fixed::from_int(160)),
            );
        } else {
            s.observe(pudge)
                .pos
                .assert_outside(west, Fixed::from_int(800));
        }
    };
    push_after(None, 1.s(), true);
    push_after(Some(3.s()), 1.s(), false);
    push_after(Some(500.ms()), 1.5.s(), true);
}
