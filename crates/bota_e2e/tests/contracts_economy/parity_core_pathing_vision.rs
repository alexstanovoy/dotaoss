//! Protocol-only E2E migration of `parity_742a_core.rs` Domain 5 (Map Geometry, Pathfinding,
//! Movement, Turn Rate, Trees, TP, Forced Movement: PATH-01..25) and Domain 6 (Vision, FoW,
//! Day/Night, Wards, True Sight, Invisibility, Scan, Smoke: VIS-02..20).

use bota_core::{
    CampKind, CellGrid, DOTA_ID, SightBlock, ability_def, cell_is_walkable, cell_is_water,
    item_def, map_of, move_towards, point_ahead, rules,
};
use bota_proto::{
    AbilityId, AbilitySlot, Angle, DamageKind, EffectId, EventKind, Fixed, HeroId, ItemId,
    ItemSlot, Order, SlotId, StatusFlags, Target, Team, UnitKind, Vec2,
};
use bota_testkit::{ARENA_EAST, ARENA_WEST, SeatHandle, SeatSpec, TestServer, item, ms, secs};

const RIVER: Vec2 = Vec2::from_ints(7500, 7500);

fn sees_seat(srv: &TestServer, viewer: SeatHandle, target: SeatHandle) -> bool {
    let slot = SlotId(target.index() as u8);
    srv.view_of(viewer)
        .units()
        .any(|u| u.kind == UnitKind::Hero && u.owner == Some(slot))
}

fn find_flat_isolated_tree(srv: &TestServer, seat: SeatHandle, clear_radius: i32) -> (usize, Vec2) {
    let statics = srv.session(seat).statics();
    let terrain = statics.terrain();
    let cells = rules::GRID_CELLS;
    let walkable = |p: Vec2| {
        statics
            .cell_of(p)
            .is_some_and(|(cx, cy)| cell_is_walkable(terrain[cy * cells + cx]))
    };
    let tier = |p: Vec2| statics.ground_tier(p);
    let trees = statics.trees();
    trees
        .iter()
        .copied()
        .enumerate()
        .find(|&(_, p)| {
            let front = p + Vec2::from_ints(-180, 0);
            let behind = p + Vec2::from_ints(260, 0);
            walkable(front)
                && walkable(behind)
                && walkable(p + Vec2::from_ints(0, 96))
                && walkable(p + Vec2::from_ints(0, -96))
                && walkable(p + Vec2::from_ints(96, 0))
                && tier(front) == tier(behind)
                && trees
                    .iter()
                    .all(|&other| other == p || !other.within(p, Fixed::from_int(clear_radius)))
        })
        .expect("flat isolated standing tree on Dota map")
}

#[test]
fn pathing_wandering_waters_edge_flight_golem_sr_turn_curve_stone_gaze_and_flying_parry() {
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

    // PATH-02: Flying courier blocked by map-edge flight blockers at (100, 100).
    let (mut srv2, [axe2, _]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::AXE).at(ARENA_WEST).level(5),
            SeatSpec::dire(HeroId::SVEN).at(ARENA_EAST),
        ])
        .build();
    let c2 = srv2.courier_unit(axe2);
    assert!(srv2.unit_view(c2).statuses.bits & StatusFlags::FLYING_MOVEMENT != 0);
    srv2.unit(c2).move_to(Vec2::from_ints(100, 100));
    srv2.advance(secs(8.0));
    let c2_pos = srv2.unit_view(c2).pos;
    assert!(
        c2_pos.x.to_int() > 500 || c2_pos.y.to_int() > 500,
        "PATH-02: flying courier blocked by map-edge flight blockers (pos={c2_pos:?})"
    );

    // PATH-05: Warlock Golem (60% Slow Resistance) under Crystal Nova 50% slow keeps 80% MS (288, not 180).
    let (mut srv5, [wl, cm]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::WARLOCK)
                .at(ARENA_WEST)
                .level(18)
                .max_abilities()
                .item(item("item_mystic_staff")),
            SeatSpec::dire(HeroId::CRYSTAL_MAIDEN)
                .at(ARENA_WEST + Vec2::from_ints(900, 0))
                .level(7)
                .learn(AbilityId::CRYSTAL_NOVA, 4),
        ])
        .build();
    let rain_id = srv5
        .view(wl)
        .abilities
        .iter()
        .find_map(|a| {
            ability_def(a.id)
                .filter(|d| d.key == "warlock_rain_of_chaos")
                .map(|_| a.id)
        })
        .unwrap();
    srv5.hero(wl).refresh();
    srv5.hero(wl)
        .cast_on(rain_id, ARENA_WEST + Vec2::from_ints(200, 0));
    srv5.wait_until(secs(2.0), "Warlock Golem spawns", |s| {
        s.find_unit(wl, |u| {
            u.owner == Some(SlotId(0)) && u.kind != UnitKind::Hero && u.kind != UnitKind::Courier
        })
        .is_some()
    });
    let golem = srv5
        .find_unit(wl, |u| {
            u.owner == Some(SlotId(0)) && u.kind != UnitKind::Hero && u.kind != UnitKind::Courier
        })
        .unwrap();
    let g_pos = srv5.unit_view(golem).pos;
    assert_eq!(srv5.unit_view(golem).move_speed, Fixed::from_int(360));
    srv5.hero(cm).refresh();
    srv5.hero(cm).cast_on(AbilityId::CRYSTAL_NOVA, g_pos);
    srv5.wait_until(secs(1.5), "Crystal Nova slows Golem", |s| {
        s.unit_view(golem).move_speed < Fixed::from_int(360)
    });
    let slowed_ms = srv5.unit_view(golem).move_speed;
    // 50% slow * (1 - 60% SR) = 20% effective slow -> 360 * 0.80 = 288 (unresisted would be 180).
    assert!(
        slowed_ms >= Fixed::from_int(280) && slowed_ms <= Fixed::from_int(296),
        "PATH-05: Warlock Golem (60% SR) under 50% Crystal Nova must retain ~288 MS, got {slowed_ms:?}"
    );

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

    // PATH-07: Medusa Stone Gaze slows facing enemy's turn rate (turns strictly less per step).
    let (mut srv7, [medusa, sven7]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::MEDUSA)
                .at(ARENA_WEST)
                .level(6)
                .learn(AbilityId::STONE_GAZE, 1),
            SeatSpec::dire(HeroId::SVEN).at(ARENA_WEST + Vec2::from_ints(250, 0)),
        ])
        .build();
    // Baseline turn speed: face West, issue East move, measure angle delta after 2 steps.
    let sp = srv7.view(sven7).pos;
    srv7.hero(sven7).face_toward(ARENA_WEST);
    srv7.advance(ms(100));
    let base_f0 = srv7.view(sven7).facing.brads;
    srv7.hero(sven7).move_to(sp + Vec2::from_ints(600, 0));
    srv7.advance(ms(33));
    let base_turn_delta = ang_diff(srv7.view(sven7).facing.brads, base_f0);
    // Reset Sven facing directly toward Medusa, cast Stone Gaze, wait until slowed, measure turn again.
    srv7.hero(sven7).at(sp).face_toward(ARENA_WEST);
    srv7.advance(ms(100));
    srv7.hero(medusa).refresh();
    srv7.hero(medusa).cast(AbilityId::STONE_GAZE);
    srv7.wait_until(secs(1.5), "Sven slowed by Stone Gaze", |s| {
        s.view(sven7).move_speed < Fixed::from_int(230)
    });
    let gaze_f0 = srv7.view(sven7).facing.brads;
    srv7.hero(sven7).move_to(sp + Vec2::from_ints(600, 0));
    srv7.advance(ms(33));
    let gaze_turn_delta = ang_diff(srv7.view(sven7).facing.brads, gaze_f0);
    assert!(
        gaze_turn_delta < base_turn_delta,
        "PATH-07: Stone Gaze must slow turn rate (base={base_turn_delta}, gaze={gaze_turn_delta})"
    );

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
fn pathing_patrol_graze_follow_gate_branch_trees_force_staff_blink_and_tp_rules() {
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

    // PATH-16 & PATH-17: Tree cut refreshes FoW on same tick; Observer Ward blocks tree respawn past 180s.
    let (mut srv16, [axe16, sven16]) = TestServer::builder()
        .map(DOTA_ID)
        .no_creeps()
        .with_fog()
        .day()
        .seats([
            SeatSpec::radiant(HeroId::AXE)
                .item(item("item_quelling_blade"))
                .item(ItemId::OBSERVER_WARD),
            SeatSpec::dire(HeroId::SVEN),
        ])
        .build();
    let (tree_idx, tree_pos) = find_flat_isolated_tree(&srv16, axe16, 320);
    let front16 = tree_pos + Vec2::from_ints(-180, 0);
    let behind16 = tree_pos + Vec2::from_ints(260, 0);
    srv16.hero(axe16).at(front16).face_toward(tree_pos);
    srv16.hero(sven16).at(behind16);
    srv16.advance(ms(100));
    assert!(
        !sees_seat(&srv16, axe16, sven16),
        "PATH-16 precondition: tree blocks Radiant sight to Dire Sven behind it"
    );
    let qb = srv16
        .view(axe16)
        .slot_of(item("item_quelling_blade"))
        .unwrap();
    srv16.hero(axe16).order(Order::Use {
        slot: qb,
        target: Target::Pos(tree_pos),
    });
    let mut same_tick_seen = None;
    for _ in 0..8 {
        if srv16
            .view_of(axe16)
            .as_view()
            .felled_trees
            .contains(&(tree_idx as u32))
        {
            same_tick_seen = Some(sees_seat(&srv16, axe16, sven16));
            break;
        }
        srv16.advance(ms(33));
    }
    assert_eq!(
        same_tick_seen,
        Some(true),
        "PATH-16: felling a tree must refresh FoW on the exact same tick"
    );
    // PATH-17: Plant Observer Ward directly on felled stump, move Axe away, advance 182s -> still felled!
    srv16
        .hero(axe16)
        .use_item_on(ItemId::OBSERVER_WARD, tree_pos);
    srv16.advance(ms(100));
    srv16.hero(axe16).at(ARENA_WEST);
    srv16.hero(sven16).at(ARENA_EAST);
    srv16.advance(secs(182.0));
    srv16.hero(axe16).at(front16);
    srv16.advance(ms(100));
    assert!(
        srv16
            .view_of(axe16)
            .as_view()
            .felled_trees
            .contains(&(tree_idx as u32)),
        "PATH-17: uncolliding Observer Ward on stump must block tree respawn"
    );

    // PATH-18: Force Staff blocked on Legion Commander during Duel.
    let (mut srv18, [lc, cm18, sven18]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::LEGION_COMMANDER)
                .at(ARENA_WEST)
                .level(6)
                .learn(AbilityId::DUEL, 1),
            SeatSpec::radiant(HeroId::CRYSTAL_MAIDEN)
                .at(ARENA_WEST + Vec2::from_ints(-150, 0))
                .item(item("item_force_staff")),
            SeatSpec::dire(HeroId::SVEN).at(ARENA_WEST + Vec2::from_ints(120, 0)),
        ])
        .build();
    srv18.hero(lc).cast_on(AbilityId::DUEL, sven18);
    srv18.wait_until(secs(1.0), "LC enters Duel", |s| {
        s.view(lc).has_effect(EffectId::DUEL)
    });
    let lc_pos0 = srv18.view(lc).pos;
    srv18.hero(cm18).use_item_on(item("item_force_staff"), lc);
    srv18.advance(secs(0.7));
    assert_eq!(
        srv18.view(lc).pos,
        lc_pos0,
        "PATH-18: Force Staff must not push Legion Commander out of Duel"
    );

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

    // PATH-23, PATH-24, PATH-25: BoT 1 Outpost TP channels 4s & doesn't penalize ally TP;
    // TELEPORT_MULTI_RADIUS == 1600; center-targeted TP lands closer to Ancient.
    assert_eq!(rules::TELEPORT_MULTI_RADIUS, 1600);
    let (mut srv23, [axe23, sven23, _]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::AXE)
                .at(ARENA_WEST)
                .item(item("item_travel_boots")),
            SeatSpec::radiant(HeroId::SVEN)
                .at(ARENA_WEST + Vec2::from_ints(-180, 0))
                .item(ItemId::TOWN_PORTAL_SCROLL),
            SeatSpec::dire(HeroId::LINA).at(ARENA_EAST),
        ])
        .build();
    let outpost = srv23
        .find_unit(axe23, |u| {
            u.kind == UnitKind::Outpost && u.team == Team::Radiant
        })
        .unwrap();
    let op_pos = srv23.unit_view(outpost).pos;
    srv23.hero(axe23).refresh();
    srv23.hero(sven23).refresh();
    srv23.hero(axe23).order(Order::Use {
        slot: ItemSlot::TOWN_PORTAL,
        target: Target::Pos(op_pos),
    });
    srv23.advance(secs(3.17));
    assert!(
        srv23.view(axe23).active_item == Some(ItemSlot::TOWN_PORTAL),
        "PATH-23: BoT 1 Outpost TP must still channel at 3.17s (4.0s total)"
    );
    srv23.wait_until(secs(1.5), "BoT 1 Outpost TP completes", |s| {
        s.view(axe23).pos.within(op_pos, Fixed::from_int(800))
    });
    // Ally Sven TP Scroll to same Outpost right after BoT must NOT get multi-TP penalty (+2s):
    // base Outpost TP is 6.0s; penalized would be 8.0s.
    srv23.hero(sven23).order(Order::Use {
        slot: ItemSlot::TOWN_PORTAL,
        target: Target::Pos(op_pos),
    });
    srv23.wait_until(
        secs(6.5),
        "Ally TP completes without BoT multi-TP penalty",
        |s| s.view(sven23).pos.within(op_pos, Fixed::from_int(800)),
    );

    // PATH-25: Center-targeted TP to Radiant Mid T1 from (12000, 12000) lands closer to Radiant Ancient.
    let (mut srv25, [axe25, _]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::AXE)
                .at(Vec2::from_ints(12_000, 12_000))
                .item(ItemId::TOWN_PORTAL_SCROLL),
            SeatSpec::dire(HeroId::SVEN).at(ARENA_EAST),
        ])
        .build();
    let rad_anc = srv25
        .unit_view(
            srv25
                .find_unit(axe25, |u| {
                    u.kind == UnitKind::Ancient && u.team == Team::Radiant
                })
                .unwrap(),
        )
        .pos;
    let rad_mid_t1 = srv25
        .find_units(axe25, |u| {
            u.kind == UnitKind::Tower && u.team == Team::Radiant
        })
        .into_iter()
        .min_by_key(|&t| srv25.unit_view(t).pos.distance_squared(RIVER))
        .unwrap();
    let t1_pos = srv25.unit_view(rad_mid_t1).pos;
    srv25.hero(axe25).refresh();
    srv25.hero(axe25).order(Order::Use {
        slot: ItemSlot::TOWN_PORTAL,
        target: Target::Pos(t1_pos),
    });
    srv25.wait_until(secs(4.5), "Axe completes TP to Radiant mid T1", |s| {
        s.view(axe25).pos.within(t1_pos, Fixed::from_int(900))
    });
    assert!(
        srv25.view(axe25).pos.distance_squared(rad_anc) < t1_pos.distance_squared(rad_anc),
        "PATH-25: center-targeted TP lands closer to Ancient than tower center"
    );
}

#[test]
fn vision_supernova_shrapnel_nearsight_remnant_corpse_fog_expose_and_truesight_linger() {
    // VIS-02: Phoenix Supernova forces temporary Daytime during Night.
    let (mut srv2, [phx, _]) = TestServer::builder()
        .arena_defaults()
        .night()
        .seats([
            SeatSpec::radiant(HeroId::PHOENIX)
                .at(ARENA_WEST)
                .level(6)
                .learn(AbilityId::SUPERNOVA, 1),
            SeatSpec::dire(HeroId::SVEN).at(ARENA_EAST),
        ])
        .build();
    assert!(srv2.is_night());
    srv2.hero(phx).cast(AbilityId::SUPERNOVA);
    srv2.wait_until(secs(1.0), "Supernova forces temporary Day", |s| {
        !s.is_night()
    });

    // VIS-03: Sniper Shrapnel illuminates point 1500u away at Night.
    let (mut srv3, [sniper, sven3]) = TestServer::builder()
        .map(DOTA_ID)
        .no_creeps()
        .with_fog()
        .night()
        .seats([
            SeatSpec::radiant(HeroId::SNIPER)
                .at(ARENA_WEST)
                .level(6)
                .learn(AbilityId::SHRAPNEL, 4),
            SeatSpec::dire(HeroId::SVEN).at(ARENA_WEST + Vec2::from_ints(1500, 0)),
        ])
        .build();
    assert!(!sees_seat(&srv3, sniper, sven3));
    srv3.hero(sniper)
        .cast_on(AbilityId::SHRAPNEL, ARENA_WEST + Vec2::from_ints(1500, 0));
    srv3.wait_until(
        secs(2.0),
        "Shrapnel illuminates Dire Sven 1500u away",
        |s| sees_seat(s, sniper, sven3),
    );

    // VIS-04: Near-sight does not pierce WALL_FLOOR FoW blocker cells.
    let mut walls = CellGrid::open();
    for cy in 98..=102 {
        walls.close_cell(100, cy);
    }
    let sight = SightBlock::of_terrain(&|_| 1, &walls);
    assert!(!sight.clear(
        Vec2::from_ints(99 * 64 + 32, 100 * 64 + 32),
        1,
        Vec2::from_ints(101 * 64 + 32, 100 * 64 + 32),
    ));

    // VIS-05: Void Spirit Shard Aether Remnant True Sight covers gaze segment (620u from origin).
    let (mut srv5, [vs, riki5]) = TestServer::builder()
        .map(DOTA_ID)
        .no_creeps()
        .with_fog()
        .seats([
            SeatSpec::radiant(HeroId::VOID_SPIRIT)
                .at(RIVER)
                .level(7)
                .learn(AbilityId::AETHER_REMNANT, 4)
                .shard(),
            SeatSpec::dire(HeroId::RIKI)
                .at(RIVER + Vec2::from_ints(565, -565))
                .level(6)
                .learn(AbilityId::CLOAK_AND_DAGGER, 1),
        ])
        .build();
    srv5.advance(secs(5.0));
    let riki_pos = srv5.view(riki5).pos;
    let rem_start = move_towards(riki_pos, RIVER, Fixed::from_int(620));
    srv5.hero(vs)
        .at(move_towards(rem_start, RIVER, Fixed::from_int(200)));
    srv5.advance(ms(100));
    assert!(!sees_seat(&srv5, vs, riki5));
    let rem_slot = srv5
        .view(vs)
        .abilities
        .iter()
        .position(|a| a.id == AbilityId::AETHER_REMNANT)
        .map(|i| AbilitySlot(i as u8))
        .unwrap();
    srv5.hero(vs).order(Order::Cast {
        slot: rem_slot,
        target: Target::Vector {
            start: rem_start,
            end: riki_pos,
        },
    });
    srv5.advance(ms(700));
    srv5.hero(vs).at(Vec2::from_ints(3000, 3000));
    srv5.advance(ms(500));
    assert!(
        sees_seat(&srv5, vs, riki5),
        "VIS-05: Aether Remnant Shard True Sight reveals invisible Riki near gaze segment end"
    );

    // VIS-06: Post-death 2s hero corpse vision shrinks when Day transitions to Night.
    let (mut srv6, [axe6, sven6, lina6]) = TestServer::builder()
        .map(DOTA_ID)
        .no_creeps()
        .with_fog()
        .day()
        .seats([
            SeatSpec::radiant(HeroId::AXE).at(Vec2::from_ints(1800, 2300)),
            SeatSpec::dire(HeroId::SVEN).at(Vec2::from_ints(15_000, 15_000)),
            SeatSpec::dire(HeroId::LINA).at(Vec2::from_ints(15_000, 15_000)),
        ])
        .build();
    // Use open flat mid river diagonal (1200u apart: 850, -850 -> ~1202u) far from Radiant towers.
    let death_pos = RIVER + Vec2::from_ints(-200, 200);
    let check_pt = death_pos + Vec2::from_ints(850, -850);
    srv6.hero(axe6).at(death_pos);
    srv6.hero(lina6).at(check_pt);
    srv6.advance(ms(100));
    assert!(sees_seat(&srv6, axe6, lina6));
    let axe_for_sven = srv6
        .find_unit(sven6, |u| {
            u.kind == UnitKind::Hero && u.team == Team::Radiant
        })
        .unwrap_or_else(|| {
            srv6.hero(sven6).at(death_pos + Vec2::from_ints(-120, 0));
            srv6.advance(ms(67));
            srv6.find_unit(sven6, |u| {
                u.kind == UnitKind::Hero && u.team == Team::Radiant
            })
            .unwrap()
        });
    srv6.deal_damage_unit(sven6, axe_for_sven, 3000, DamageKind::Pure);
    srv6.hero(sven6).at(Vec2::from_ints(15_000, 15_000));
    srv6.wait_for_death(axe6, secs(1.0));
    assert!(
        sees_seat(&srv6, axe6, lina6),
        "VIS-06 precondition: 2s corpse vision sees 1200u during Day"
    );
    srv6.time_of_day(true);
    srv6.advance(ms(200));
    assert!(
        !sees_seat(&srv6, axe6, lina6),
        "VIS-06: post-death vision must shrink to 800u when Day transitions to Night"
    );

    // VIS-07: Unit-targeted Dagon 5 from Fog of War exposes caster to enemy.
    let (mut srv7, [axe7, sven7]) = TestServer::builder()
        .map(DOTA_ID)
        .no_creeps()
        .with_fog()
        .night()
        .seats([
            SeatSpec::radiant(HeroId::AXE)
                .at(ARENA_WEST + Vec2::from_ints(860, 100))
                .item(item("item_dagon_5"))
                .item(item("item_aether_lens"))
                .item(ItemId::OBSERVER_WARD),
            SeatSpec::dire(HeroId::SVEN).at(ARENA_WEST + Vec2::from_ints(860, 0)),
        ])
        .build();
    srv7.hero(axe7).use_item_on(
        ItemId::OBSERVER_WARD,
        ARENA_WEST + Vec2::from_ints(860, 100),
    );
    srv7.hero(axe7).at(ARENA_WEST);
    srv7.advance(ms(150));
    assert!(!sees_seat(&srv7, sven7, axe7));
    srv7.hero(axe7).use_item_on(item("item_dagon_5"), sven7);
    srv7.advance(ms(120));
    assert!(
        sees_seat(&srv7, sven7, axe7),
        "VIS-07: unit-targeted Dagon from Fog must expose caster"
    );

    // VIS-08: Sniper attacking from Fog exposes attacker on the exact launch tick.
    let (mut srv8, [sniper8, sven8]) = TestServer::builder()
        .map(DOTA_ID)
        .no_creeps()
        .with_fog()
        .night()
        .seats([
            SeatSpec::radiant(HeroId::SNIPER)
                .at(ARENA_WEST + Vec2::from_ints(860, 100))
                .level(10)
                .learn(AbilityId::TAKE_AIM, 4)
                .item(item("item_dragon_lance"))
                .item(ItemId::OBSERVER_WARD),
            SeatSpec::dire(HeroId::SVEN).at(ARENA_WEST + Vec2::from_ints(860, 0)),
        ])
        .build();
    srv8.hero(sniper8).use_item_on(
        ItemId::OBSERVER_WARD,
        ARENA_WEST + Vec2::from_ints(860, 100),
    );
    srv8.hero(sniper8).at(ARENA_WEST);
    srv8.advance(ms(150));
    assert!(!sees_seat(&srv8, sven8, sniper8));
    srv8.hero(sniper8).attack(sven8);
    let mut seen_on_launch = None;
    for _ in 0..30 {
        srv8.advance(ms(33));
        if !srv8.view_of(sniper8).as_view().projectiles.is_empty() {
            seen_on_launch = Some(sees_seat(&srv8, sven8, sniper8));
            break;
        }
    }
    assert_eq!(
        seen_on_launch,
        Some(true),
        "VIS-08: attacking from fog must expose attacker on the exact launch tick"
    );

    // VIS-09: True Sight aura lingers 0.5s after invisible Riki exits Sentry radius.
    let (mut srv9, [axe9, riki9]) = TestServer::builder()
        .map(DOTA_ID)
        .no_creeps()
        .with_fog()
        .day()
        .seats([
            SeatSpec::radiant(HeroId::AXE)
                .at(ARENA_WEST)
                .item(ItemId::SENTRY_WARD),
            SeatSpec::dire(HeroId::RIKI)
                .at(ARENA_WEST + Vec2::from_ints(500, 0))
                .level(6)
                .learn(AbilityId::CLOAK_AND_DAGGER, 1),
        ])
        .build();
    let exit_spot = ARENA_WEST + Vec2::from_ints(1200, 0);
    srv9.hero(axe9).use_item_on(ItemId::SENTRY_WARD, ARENA_WEST);
    srv9.wait_until(secs(1.0), "Sentry Ward planted", |s| {
        s.find_unit(axe9, |u| u.kind == UnitKind::WardSentry)
            .is_some()
    });
    srv9.hero(axe9).at(exit_spot).item(ItemId::OBSERVER_WARD);
    srv9.hero(axe9)
        .use_item_on(ItemId::OBSERVER_WARD, exit_spot);
    srv9.wait_until(secs(1.0), "Observer Ward planted", |s| {
        s.find_unit(axe9, |u| u.kind == UnitKind::Ward).is_some()
    });
    srv9.hero(axe9).at(ARENA_WEST);
    srv9.advance(secs(5.0));
    assert!(sees_seat(&srv9, axe9, riki9));
    srv9.hero(riki9).at(exit_spot);
    srv9.advance(ms(167));
    assert!(
        sees_seat(&srv9, axe9, riki9),
        "VIS-09: invisible Riki stays revealed during 0.5s True Sight linger"
    );
    srv9.advance(ms(500));
    assert!(
        !sees_seat(&srv9, axe9, riki9),
        "VIS-09: invisible Riki hides once 0.5s True Sight linger expires"
    );
}

#[test]
fn vision_gem_scan_aoe_split_shot_dust_deward_bound_spirit_bear_scan_smoke_and_ground_zones() {
    // VIS-10 & VIS-19: Tower True Sight radius 860 & Smoke of Deceit 1.0s CD.
    assert_eq!(rules::TOWER_TRUE_SIGHT, 860);
    assert_eq!(
        item_def(item("item_smoke_of_deceit")).unwrap().cooldown,
        rules::TICKS_PER_SECOND
    );

    // VIS-11: Gem active scan reveals hidden units in fog WITHOUT lighting terrain FoW (planted tree stays fogged).
    let (mut srv11, [axe11, sven11]) = TestServer::builder()
        .map(DOTA_ID)
        .no_creeps()
        .with_fog()
        .night()
        .seats([
            SeatSpec::radiant(HeroId::AXE).item(item("item_gem")),
            SeatSpec::dire(HeroId::SVEN)
                .item(ItemId::IRON_BRANCH)
                .item(ItemId::OBSERVER_WARD),
        ])
        .build();
    let (_, tree11) = find_flat_isolated_tree(&srv11, axe11, 200);
    let front11 = tree11 + Vec2::from_ints(-110, 0);
    let scan_pt = tree11 + Vec2::from_ints(150, 0);
    srv11.hero(sven11).at(scan_pt + Vec2::from_ints(80, 0));
    srv11.hero(sven11).use_item_on(ItemId::IRON_BRANCH, scan_pt);
    srv11.wait_until(secs(1.0), "Dire Iron Branch planted", |s| {
        !s.view_of(sven11).as_view().planted_trees.is_empty()
    });
    srv11
        .hero(sven11)
        .use_item_on(ItemId::OBSERVER_WARD, scan_pt + Vec2::from_ints(0, 110));
    srv11.wait_until(secs(1.0), "Dire Observer Ward planted", |s| {
        s.find_unit(sven11, |u| u.kind == UnitKind::Ward && u.team == Team::Dire)
            .is_some()
    });
    srv11.hero(sven11).at(Vec2::from_ints(15_000, 15_000));
    srv11.hero(axe11).at(front11).face_toward(scan_pt);
    srv11.advance(ms(150));
    assert!(srv11.view_of(axe11).as_view().planted_trees.is_empty());
    assert!(
        srv11
            .find_unit(axe11, |u| u.kind == UnitKind::Ward && u.team == Team::Dire)
            .is_none()
    );
    srv11.hero(axe11).use_item_on(item("item_gem"), scan_pt);
    srv11.advance(ms(200));
    assert!(
        srv11
            .find_unit(axe11, |u| u.kind == UnitKind::Ward && u.team == Team::Dire)
            .is_some(),
        "VIS-11: Gem active scan reveals hidden enemy ward"
    );
    assert!(
        srv11.view_of(axe11).as_view().planted_trees.is_empty(),
        "VIS-11: Gem active scan must NOT light terrain FoW (planted tree stays fogged)"
    );

    // VIS-12: Passive Gem (900u) + Gleipnir (+60 AoE) reveals invisible Riki at 945u during Daytime.
    let (mut srv12, [axe12, riki12]) = TestServer::builder()
        .map(DOTA_ID)
        .no_creeps()
        .with_fog()
        .day()
        .seats([
            SeatSpec::radiant(HeroId::AXE)
                .at(ARENA_WEST)
                .item(item("item_gem"))
                .item(item("item_gungir")),
            SeatSpec::dire(HeroId::RIKI)
                .at(ARENA_WEST + Vec2::from_ints(945, 0))
                .level(6)
                .learn(AbilityId::CLOAK_AND_DAGGER, 1),
        ])
        .build();
    srv12.advance(secs(5.0));
    assert!(
        sees_seat(&srv12, axe12, riki12),
        "VIS-12: passive Gem with Gleipnir bonus_aoe must reveal invisible Riki at 945u"
    );

    // VIS-13: Shadow Blade does not grant phased during fade; Split Shot toggle preserves invisibility.
    let (mut srv13, [medusa13, _]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::MEDUSA)
                .at(ARENA_WEST)
                .level(6)
                .learn(AbilityId::SPLIT_SHOT, 4)
                .item(item("item_invis_sword")),
            SeatSpec::dire(HeroId::SVEN).at(ARENA_EAST),
        ])
        .build();
    srv13.hero(medusa13).use_item(item("item_invis_sword"));
    srv13.advance(ms(33));
    assert!(
        srv13.view(medusa13).statuses.bits & StatusFlags::PHASED == 0,
        "VIS-13: Shadow Blade must not phase during fade time"
    );
    srv13.wait_until(secs(1.0), "Medusa becomes invisible", |s| {
        s.view(medusa13).statuses.bits & StatusFlags::INVISIBLE != 0
    });
    srv13.hero(medusa13).cast(AbilityId::SPLIT_SHOT);
    srv13.advance(ms(100));
    assert!(
        srv13.view(medusa13).statuses.bits & StatusFlags::INVISIBLE != 0,
        "VIS-13: toggling Split Shot (IGNORE_INVISIBLE) preserves invisibility"
    );

    // VIS-14: Dust of Appearance lingering ground zone reveals neutral creeps spawned inside it.
    let (mut srv14, [axe14, _]) = TestServer::builder()
        .map(DOTA_ID)
        .no_creeps()
        .all_vision(true)
        .seats([
            SeatSpec::radiant(HeroId::AXE).item(item("item_dust")),
            SeatSpec::dire(HeroId::SVEN),
        ])
        .build();
    let camp14 = map_of(DOTA_ID)
        .camps
        .iter()
        .find(|c| c.kind == CampKind::Small && !c.flooded)
        .unwrap();
    srv14.hero(axe14).at(camp14.pos + Vec2::from_ints(550, 0));
    srv14.hero(axe14).use_item(item("item_dust"));
    srv14.advance(ms(100));
    // Spawn neutrals inside the active 1050u Dust lingering zone (Axe is outside camp box at 550u).
    srv14.spawn_neutrals();
    srv14.advance(ms(500));
    let dusted_neutral = srv14.find_unit(axe14, |u| {
        u.kind == UnitKind::CreepNeutral
            && u.pos.within(camp14.pos, Fixed::from_int(500))
            && u.effects
                .iter()
                .any(|e| e.id == EffectId::DUST_OF_APPEARANCE)
    });
    assert!(
        dusted_neutral.is_some(),
        "VIS-14: neutral creep inside active Dust lingering zone receives DUST_OF_APPEARANCE"
    );

    // VIS-16: Deward gold credit includes +8u ward bound (Observer at 1055u from CM Sentry).
    let (mut srv16, [cm16, axe16, sven16]) = TestServer::builder()
        .map(DOTA_ID)
        .no_creeps()
        .with_fog()
        .seats([
            SeatSpec::radiant(HeroId::CRYSTAL_MAIDEN).item(ItemId::SENTRY_WARD),
            SeatSpec::radiant(HeroId::AXE),
            SeatSpec::dire(HeroId::SVEN).item(ItemId::OBSERVER_WARD),
        ])
        .build();
    // Pick a guaranteed walkable flat pair exactly 1055u apart on the Dota map (no trees/cliffs).
    let (sentry16, obs_pos) = {
        let st = srv16.session(cm16).statics();
        let ter = st.terrain();
        let n = rules::GRID_CELLS;
        let ok = |p: Vec2| {
            st.cell_of(p)
                .is_some_and(|(cx, cy)| cell_is_walkable(ter[cy * n + cx]))
                && st
                    .trees()
                    .iter()
                    .all(|&t| !t.within(p, Fixed::from_int(140)))
        };
        let mut pair = None;
        'scan: for y in (4000..12000).step_by(200) {
            for x in (4000..11000).step_by(200) {
                let a = Vec2::from_ints(x, y);
                let b = a + Vec2::from_ints(1055, 0);
                if ok(a)
                    && ok(b)
                    && ok(b + Vec2::from_ints(80, 0))
                    && ok(b + Vec2::from_ints(-80, 0))
                    && st.ground_tier(a) == st.ground_tier(b)
                {
                    pair = Some((a, b));
                    break 'scan;
                }
            }
        }
        pair.expect("flat walkable pair 1055u apart")
    };
    srv16.hero(cm16).at(sentry16);
    srv16.hero(axe16).at(obs_pos + Vec2::from_ints(80, 0));
    srv16.hero(sven16).at(obs_pos + Vec2::from_ints(-80, 0));
    srv16.hero(cm16).use_item_on(ItemId::SENTRY_WARD, sentry16);
    srv16.wait_until(secs(1.0), "CM plants Sentry Ward", |s| {
        s.find_unit(cm16, |u| {
            u.kind == UnitKind::WardSentry && u.team == Team::Radiant
        })
        .is_some()
    });
    srv16
        .hero(sven16)
        .use_item_on(ItemId::OBSERVER_WARD, obs_pos);
    srv16.wait_until(secs(1.0), "Sven plants Observer Ward", |s| {
        s.find_unit(sven16, |u| u.kind == UnitKind::Ward && u.team == Team::Dire)
            .is_some()
    });
    srv16.hero(cm16).at(Vec2::from_ints(3000, 3000));
    srv16.hero(sven16).at(Vec2::from_ints(15_000, 15_000));
    srv16.advance(ms(150));
    let obs16 = srv16
        .find_unit(axe16, |u| u.kind == UnitKind::Ward && u.team == Team::Dire)
        .expect("VIS-16 precondition: Observer Ward at 1055u revealed by Sentry (1050+8)");
    let cm_g0 = srv16.player(cm16).gold.unwrap();
    srv16.hero(axe16).attack(obs16);
    srv16.wait_until(secs(4.0), "Axe destroys Dire Observer Ward", |s| {
        s.try_unit_view(obs16).is_none()
    });
    assert!(
        srv16.player(cm16).gold.unwrap() - cm_g0 >= 100,
        "VIS-16: Sentry owner CM receives >=100g Observer deward bounty at 1055u"
    );

    // VIS-17 & VIS-18: Scan detects lone enemy Spirit Bear; Spirit Bear within 500u breaks Smoke.
    let (mut srv17, [axe17, ld17]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::AXE)
                .at(ARENA_WEST)
                .item(item("item_smoke_of_deceit")),
            SeatSpec::dire(HeroId::LONE_DRUID)
                .at(ARENA_EAST)
                .level(7)
                .max_abilities(),
        ])
        .build();
    srv17.start_game();
    srv17.hero(axe17).refresh();
    srv17.hero(ld17).cast(AbilityId::SPIRIT_BEAR);
    srv17.wait_until(secs(2.0), "Dire Spirit Bear spawns", |s| {
        s.find_unit(ld17, |u| u.kind == UnitKind::CreepHero)
            .is_some()
    });
    let bear17 = srv17
        .find_unit(ld17, |u| u.kind == UnitKind::CreepHero)
        .unwrap();
    srv17.hero(ld17).at(Vec2::from_ints(15_000, 15_000));
    srv17.unit(bear17).at(RIVER);
    srv17.clear_events();
    srv17.hero(axe17).order(Order::Scan { at: RIVER });
    srv17.wait_until(secs(1.5), "Scan detects Dire Spirit Bear", |s| {
        s.events_for(axe17).raw().iter().any(
            |e| matches!(&e.kind, EventKind::Scan { radars, .. } if radars.iter().any(|r| r.found)),
        )
    });
    srv17.unit(bear17).at(Vec2::from_ints(15_000, 15_000));
    srv17.hero(axe17).use_item(item("item_smoke_of_deceit"));
    srv17.advance(ms(100));
    assert!(srv17.view(axe17).has_effect(EffectId::RUNE_DISGUISE));
    srv17.unit(bear17).at(ARENA_WEST + Vec2::from_ints(500, 0));
    srv17.wait_until(secs(1.0), "Spirit Bear breaks Axe Smoke", |s| {
        !s.view(axe17).has_effect(EffectId::RUNE_DISGUISE)
    });

    // VIS-20: Enemy ground zone (Warlock Upheaval) visible when 650u edge overlaps vision even with fogged center.
    let (mut srv20, [axe20, wl20]) = TestServer::builder()
        .map(DOTA_ID)
        .no_creeps()
        .with_fog()
        .night()
        .seats([
            SeatSpec::radiant(HeroId::AXE).at(RIVER),
            SeatSpec::dire(HeroId::WARLOCK)
                .at(RIVER + Vec2::from_ints(950, -950))
                .level(7)
                .learn(AbilityId::UPHEAVAL, 4),
        ])
        .build();
    let zone_center = RIVER + Vec2::from_ints(707, -707);
    srv20.hero(wl20).refresh();
    srv20.hero(wl20).cast_on(AbilityId::UPHEAVAL, zone_center);
    srv20.wait_until(
        secs(1.5),
        "Radiant sees enemy Upheaval edge overlapping vision",
        |s| {
            !s.view_of(wl20).as_view().ground_zones.is_empty()
                && !s.view_of(axe20).as_view().ground_zones.is_empty()
        },
    );
}
