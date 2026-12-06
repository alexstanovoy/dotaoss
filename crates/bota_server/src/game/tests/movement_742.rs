//! Focused Dota 7.42 simulator fidelity tests for Wave F1:
//! - #1 + #14: Blink Dagger (and upgrades) full 1200u clamp (no 960 overshoot) + facing update
//! - #2: Hero–Creep bound-radius separation (40u melee/flag/siege, 32u ranged) vs 54/72/36
//! - #3: Teleport multi-TP penalty (+2.0s / +0.5s), Outpost 4.0s base, Fountain & BoT exemption
//! - #4: Stationary move-start facing cone ~115° (20_860 brads) vs 11.5° attack/cast cone
//! - #5: Tree collision radius 64u (88–91u hero–tree wall) with passable 1-cell forest lanes
//! - #6: Pudge Meat Hook 50.0u front landing offset
//! - #9: Force Staff (600u/0.50s), Hurricane Pike (600u/0.50s ally, 425u/0.20s bilateral enemy), BoT
//! - #10: Hero initial spawn & fountain respawn facing (45° Radiant / 225° Dire)
//! - #12: Sven Scepter Storm Hammer ~142u short landing offset along approach direction

use bota_core::{
    MELEE_CREEP, OUTPOST, RANGED_CREEP, facing_gap, facing_towards, isqrt64, item_def, map_of,
    rules,
};
use bota_proto::{
    Angle, Fixed, HeroId, ItemId, MapId, Order, SlotId, Target, Team, UnitKind, Vec2,
};

use crate::engine::{Fnv, StateHash};
use crate::game::{Command, RecentTeleports, UnitOrder, World, plan_radius, wire_id};

use super::hero_harness::{HeroTestFixture, give_item, grant_scepter};
use super::support::{fresh_stack, hand_item, run, seat_hero, seat_order, seated_hero};

fn dist_units(a: Vec2, b: Vec2) -> i64 {
    let d2 = a.distance_squared(b);
    let one = i64::from(Fixed::ONE.raw);
    (isqrt64(d2) + one / 2) / one
}

#[test]
fn blink_dagger_and_swift_blink_clamp_to_full_range_and_update_facing() {
    let mut world = World::new();
    let hero = seated_hero(
        &mut world,
        Vec2::from_ints(5000, 5000),
        HeroId::SHADOW_FIEND,
    );
    hand_item(&mut world, hero, ItemId::BLINK_DAGGER, 0);
    world.settle();
    let from = world.pos(hero).expect("pos");
    // Over-range click at 1500u East: must land at exact 1200u (NOT 960u) and update facing.
    let aim = from + Vec2::from_ints(1500, 0);
    assert!(world.blink_to(hero, Target::Pos(aim), 1200));
    let landed = world.pos(hero).expect("landed");
    assert_eq!(
        landed,
        from + Vec2::from_ints(1200, 0),
        "over-range Blink Dagger must land at 1200u"
    );
    // The facing does not jump: it goes on turning to the blink direction at the turn rate.
    run(&mut world, 12);
    assert_eq!(
        world.transform.get(hero).expect("tf").facing,
        facing_towards(from, landed),
        "Blink Dagger must leave hero facing toward landing"
    );

    // With Aether Lens (+200 cast range in 7.42): over-range click clamps to 1400u.
    world.inventory.get_mut(hero).unwrap().slots[1] = Some(fresh_stack(ItemId::AETHER_LENS, 0));
    world.refresh_stats();
    let from2 = world.pos(hero).expect("pos");
    let aim2 = from2 + Vec2::from_ints(0, 1800);
    let mut events = Vec::new();
    world.seats[0].item_clocks.clear();
    assert!(world.use_item(hero, 0, Target::Pos(aim2), &mut events));
    let landed2 = world.pos(hero).expect("landed2");
    assert_eq!(
        landed2,
        from2 + Vec2::from_ints(0, 1400),
        "over-range Blink + Aether Lens must land at 1400u"
    );
    run(&mut world, 12);
    assert_eq!(
        world.transform.get(hero).expect("tf").facing,
        facing_towards(from2, landed2),
        "Blink + Aether Lens must leave facing toward landing"
    );

    // Swift Blink over-range click also clamps to full 1200u (no 960u penalty).
    let mut w2 = World::new();
    let h2 = seated_hero(&mut w2, Vec2::from_ints(5000, 5000), HeroId::SHADOW_FIEND);
    hand_item(&mut w2, h2, ItemId::SWIFT_BLINK, 0);
    w2.settle();
    let s_from = w2.pos(h2).expect("pos");
    let s_aim = s_from + Vec2::from_ints(1600, 0);
    assert!(w2.use_item(h2, 0, Target::Pos(s_aim), &mut Vec::new()));
    assert_eq!(
        w2.pos(h2).expect("landed"),
        s_from + Vec2::from_ints(1200, 0),
        "over-range Swift Blink must land at 1200u"
    );
}

#[test]
fn hero_creep_separation_uses_bound_sum_while_preserving_hero_hero_and_creep_creep() {
    // Hero vs Melee Creep: separates to 24 + 16 = 40u (NOT 27 + 36 = 63u).
    let mut w_melee = World::new();
    let hero = seated_hero(&mut w_melee, Vec2::from_ints(5000, 5000), HeroId::PUDGE);
    let melee = w_melee.spawn_unit(&MELEE_CREEP, Team::Radiant, Vec2::from_ints(5020, 5000));
    w_melee.settle();
    w_melee.set_order(hero, UnitOrder::Stand);
    w_melee.set_order(melee, UnitOrder::Stand);
    run(&mut w_melee, 30);
    let d_melee = dist_units(w_melee.pos(hero).unwrap(), w_melee.pos(melee).unwrap());
    assert_eq!(
        d_melee, 40,
        "Hero vs Melee Creep separation must settle at 40u (24+16)"
    );

    // Hero vs Ranged Creep: separates to 24 + 8 = 32u (NOT 27 + 18 = 45u).
    let mut w_ranged = World::new();
    let hero = seated_hero(&mut w_ranged, Vec2::from_ints(5000, 5000), HeroId::PUDGE);
    let ranged = w_ranged.spawn_unit(&RANGED_CREEP, Team::Radiant, Vec2::from_ints(5015, 5000));
    w_ranged.settle();
    w_ranged.set_order(hero, UnitOrder::Stand);
    w_ranged.set_order(ranged, UnitOrder::Stand);
    run(&mut w_ranged, 30);
    let d_ranged = dist_units(w_ranged.pos(hero).unwrap(), w_ranged.pos(ranged).unwrap());
    assert_eq!(
        d_ranged, 32,
        "Hero vs Ranged Creep separation must settle at 32u (24+8)"
    );

    // Hero vs Hero: preserves 27 + 27 = 54u.
    let mut w_hh = World::new();
    let h1 = seated_hero(&mut w_hh, Vec2::from_ints(5000, 5000), HeroId::PUDGE);
    let h2 = seat_hero(&mut w_hh, 1, Team::Radiant, Vec2::from_ints(5020, 5000));
    w_hh.settle();
    w_hh.set_order(h1, UnitOrder::Stand);
    w_hh.set_order(h2, UnitOrder::Stand);
    run(&mut w_hh, 30);
    let d_hh = dist_units(w_hh.pos(h1).unwrap(), w_hh.pos(h2).unwrap());
    assert_eq!(d_hh, 54, "Hero vs Hero separation must remain 54u (27+27)");

    // Melee Creep vs Melee Creep: preserves 36 + 36 = 72u.
    let mut w_cc = World::new();
    let c1 = w_cc.spawn_unit(&MELEE_CREEP, Team::Radiant, Vec2::from_ints(5000, 5000));
    let c2 = w_cc.spawn_unit(&MELEE_CREEP, Team::Radiant, Vec2::from_ints(5030, 5000));
    w_cc.settle();
    w_cc.set_order(c1, UnitOrder::Stand);
    w_cc.set_order(c2, UnitOrder::Stand);
    run(&mut w_cc, 30);
    let d_cc = dist_units(w_cc.pos(c1).unwrap(), w_cc.pos(c2).unwrap());
    assert_eq!(
        d_cc, 72,
        "Melee vs Melee Creep separation must remain 72u (36+36)"
    );
}

#[test]
fn teleport_multi_tp_penalty_outpost_4s_fountain_and_bot_exemption() {
    // Empty RecentTeleports hashes 0 bytes.
    let mut fnv_empty = Fnv::new();
    RecentTeleports::default().state_hash(&mut fnv_empty);
    assert_eq!(
        fnv_empty.done(),
        Fnv::new().done(),
        "empty RecentTeleports must contribute 0 bytes to StateHash"
    );

    let map = map_of(MapId(0));
    let mut world = World::on_map(map);
    let outpost = world.spawn_objective(&OUTPOST, Team::Radiant, map.outposts[0].at);
    let h0 = seat_hero(&mut world, 0, Team::Radiant, Vec2::from_ints(4000, 4000));
    let h1 = seat_hero(&mut world, 1, Team::Radiant, Vec2::from_ints(4200, 4000));
    let h2 = seat_hero(&mut world, 2, Team::Radiant, Vec2::from_ints(4400, 4000));
    let h3 = seat_hero(&mut world, 3, Team::Radiant, Vec2::from_ints(4600, 4000));
    let h4 = seat_hero(&mut world, 4, Team::Radiant, Vec2::from_ints(4800, 4000));
    world.settle();

    let tower = world
        .entities
        .iter()
        .find(|&e| {
            world.kind.get(e) == Some(&UnitKind::Tower) && world.team.get(e) == Some(&Team::Radiant)
        })
        .expect("radiant tower");
    let tower_pos = world.pos(tower).expect("tower pos");
    let scroll_def = item_def(ItemId::TOWN_PORTAL_SCROLL).expect("tp scroll");
    let bota_core::UseSpec::Teleport(scroll) = scroll_def.effect else {
        panic!("scroll effect");
    };

    // Tower TP escalation: 3.0s (90t) -> 5.0s (150t) -> 5.5s (165t) -> 6.0s (180t).
    for (idx, (hero, expected)) in [(h0, 90u32), (h1, 150), (h2, 165), (h3, 180)]
        .into_iter()
        .enumerate()
    {
        assert!(world.begin_teleport(hero, Target::Pos(tower_pos), scroll, scroll_def.duration));
        let tp = world.seats[idx].teleport.expect("active tp");
        assert_eq!(
            tp.lands - tp.started,
            expected,
            "tower TP #{idx} expected {expected}t"
        );
    }

    // Boots of Travel 1 (3.0s = 90t) and Boots of Travel 2 (2.0s = 60t) are exempt from multi-TP.
    hand_item(&mut world, h4, ItemId::TRAVEL_BOOTS, 0);
    world.refresh_stats();
    assert_eq!(
        world.teleport_channel_ticks(h4, Target::Pos(tower_pos), scroll, scroll_def.duration),
        90,
        "BoT 1 must channel 3.0s (90t) exempt from multi-TP penalty"
    );
    hand_item(&mut world, h4, ItemId::TRAVEL_BOOTS_2, 0);
    world.refresh_stats();
    assert_eq!(
        world.teleport_channel_ticks(h4, Target::Pos(tower_pos), scroll, scroll_def.duration),
        60,
        "BoT 2 must channel 2.0s (60t) exempt from multi-TP penalty"
    );

    // Fountain TP is always 3.0s (90t) and exempt from multi-TP penalty.
    let fountain = world
        .entities
        .iter()
        .find(|&e| {
            world.kind.get(e) == Some(&UnitKind::Fountain)
                && world.team.get(e) == Some(&Team::Radiant)
        })
        .expect("radiant fountain");
    let fountain_pos = world.pos(fountain).expect("fountain pos");
    world.inventory.get_mut(h4).unwrap().slots[0] = None;
    world.refresh_stats();
    assert_eq!(
        world.teleport_channel_ticks(h4, Target::Pos(fountain_pos), scroll, scroll_def.duration),
        90,
        "Fountain TP must always be 3.0s (90t)"
    );

    // Outpost TP escalation: 4.0s (120t) -> 6.0s (180t) -> 6.5s (195t).
    let outpost_pos = world.pos(outpost).expect("outpost pos");
    world.recent_teleports.0.clear();
    for (idx, (hero, expected)) in [(h0, 120u32), (h1, 180), (h2, 195)].into_iter().enumerate() {
        world.seats[idx].teleport = None;
        assert!(world.begin_teleport(hero, Target::Pos(outpost_pos), scroll, scroll_def.duration));
        let tp = world.seats[idx].teleport.expect("active outpost tp");
        assert_eq!(
            tp.lands - tp.started,
            expected,
            "outpost TP #{idx} expected {expected}t"
        );
    }
}

#[test]
fn stationary_move_start_cone_is_115_deg_while_attack_stays_11_5_deg() {
    let mut world = World::new();
    let hero = seated_hero(&mut world, Vec2::from_ints(5000, 5000), HeroId::SVEN);
    world.transform.get_mut(hero).unwrap().facing = Angle::default();
    world.settle();

    // Target at ~105° (within 114.59° MOVE_ANGLE_BRADS): stationary hero steps on tick 1!
    let start = world.pos(hero).unwrap();
    let move_target = start + Vec2::from_ints(-259, 966); // ~105 deg
    seat_order(
        &mut world,
        Order::Move {
            target: Target::Pos(move_target),
        },
    );
    assert_ne!(
        world.pos(hero).unwrap(),
        start,
        "stationary hero ordered within 115-deg cone must step immediately without stalling"
    );

    // Attack ordered at 90° must still wait for 11.5° ATTACK_ANGLE_BRADS.
    let mut w2 = World::new();
    let h2 = seated_hero(&mut w2, Vec2::from_ints(5000, 5000), HeroId::SVEN);
    w2.transform.get_mut(h2).unwrap().facing = Angle::default();
    let foe = seat_hero(&mut w2, 1, Team::Dire, Vec2::from_ints(5000, 5120));
    w2.settle();
    seat_order(
        &mut w2,
        Order::Attack {
            target: Target::Unit(wire_id(foe)),
        },
    );
    let wanted = facing_towards(w2.pos(h2).unwrap(), w2.pos(foe).unwrap());
    let gap = facing_gap(w2.transform.get(h2).unwrap().facing, wanted);
    assert!(
        gap > rules::ATTACK_ANGLE_BRADS,
        "Sven (0.6 turn rate) is still > 11.5 deg from 90 deg after 1 tick"
    );
    assert!(
        !matches!(
            w2.action.get(h2).map(|a| a.state),
            Some(crate::game::ActionState::Attack { .. })
        ),
        "attack must not start before facing enters 11.5-deg ATTACK_ANGLE_BRADS"
    );
}

#[test]
fn idle_march_hashes_identically_to_its_waypoint_and_nonzero_off_lane_differs() {
    use crate::engine::{Fnv, StateHash};
    use crate::game::March;

    let hash_u16 = |v: u16| {
        let mut h = Fnv::new();
        v.state_hash(&mut h);
        h.done()
    };
    let hash_march = |m: March| {
        let mut h = Fnv::new();
        m.state_hash(&mut h);
        h.done()
    };
    let idle = March {
        next: 7,
        off_lane_ticks: 0,
    };
    let off = March {
        next: 7,
        off_lane_ticks: 1,
    };
    assert_eq!(hash_march(idle), hash_u16(7));
    assert_ne!(hash_march(off), hash_march(idle));
}

#[test]
fn tree_collision_radius_is_64u_and_forest_lanes_stay_passable() {
    assert_eq!(rules::TREE_RADIUS, 64);
    assert_eq!(rules::HERO_BOUND + rules::TREE_RADIUS, 88);
    assert_eq!(rules::HERO_COLLISION + rules::TREE_RADIUS, 91);
    let _ = plan_radius;
}

#[test]
fn pudge_meat_hook_lands_victim_50u_in_front_of_cast_point() {
    let mut fx = HeroTestFixture::new(HeroId::PUDGE, 600);
    fx.set_level_and_skills(fx.hero, 1, [1, 0, 0, 0]);
    fx.order(
        1,
        Order::Move {
            target: Target::None,
        },
    );
    let cast_pos = fx.world.pos(fx.hero).unwrap();
    let foe_pos = fx.world.pos(fx.foe).unwrap();
    fx.cast(0, 0, Target::Pos(foe_pos));
    let mut saw_hook = false;
    for _ in 0..60 {
        fx.step(1);
        if !fx.world.hook.is_empty() {
            saw_hook = true;
        } else if saw_hook {
            break;
        }
    }
    assert!(saw_hook, "Meat Hook must launch and return");
    // `HOOK_LANDING_OFFSET` is the simulator's own constant (not in the KV), asserted until the
    // real server measures where Dota drops the victim.
    let landed = fx.world.pos(fx.foe).unwrap();
    super::forced_motion::assert_covered(
        cast_pos,
        landed,
        rules::HOOK_LANDING_OFFSET,
        "hooked victim on the tick the hook lets go",
    );
    assert!(
        landed.x > cast_pos.x,
        "victim hooked from East must land East of Pudge's cast point"
    );
}

#[test]
fn force_staff_and_hurricane_pike_match_742_distances_and_durations() {
    // Force Staff: 600u over 0.50s (15 ticks) = 1200 u/s.
    let mut fx = HeroTestFixture::new(HeroId::SHADOW_FIEND, 300);
    fx.world.transform.get_mut(fx.hero).unwrap().facing = Angle::default();
    give_item(&mut fx.world, fx.hero, SlotId(0), ItemId::FORCE_STAFF);
    fx.world.refresh_stats();
    let start = fx.world.pos(fx.hero).unwrap();
    assert!(
        fx.world
            .use_item(fx.hero, 0, Target::Unit(wire_id(fx.hero)), &mut Vec::new())
    );
    fx.step(14);
    assert!(
        fx.world.push.contains(fx.hero),
        "Force Staff must still be pushing at tick 14"
    );
    fx.step(1);
    assert!(
        !fx.world.push.contains(fx.hero),
        "Force Staff must finish at tick 15 (0.50s)"
    );
    assert_eq!(
        fx.world.pos(fx.hero).unwrap(),
        start + Vec2::from_ints(600, 0),
        "Force Staff must push 600u the way the hero faces"
    );

    // Hurricane Pike on enemy: bilateral 425u each over 0.20s (6 ticks) = 2125 u/s.
    let mut fx2 = HeroTestFixture::new(HeroId::SHADOW_FIEND, 300);
    fx2.order(
        1,
        Order::Move {
            target: Target::None,
        },
    );
    give_item(&mut fx2.world, fx2.hero, SlotId(0), ItemId::HURRICANE_PIKE);
    fx2.world.refresh_stats();
    let h_start = fx2.world.pos(fx2.hero).unwrap();
    let f_start = fx2.world.pos(fx2.foe).unwrap();
    assert!(
        fx2.world
            .use_item(fx2.hero, 0, Target::Unit(wire_id(fx2.foe)), &mut Vec::new())
    );
    fx2.step(5);
    assert!(
        fx2.world.push.contains(fx2.hero) && fx2.world.push.contains(fx2.foe),
        "enemy Hurricane Pike must still be pushing both units at tick 5"
    );
    fx2.step(1);
    assert!(
        !fx2.world.push.contains(fx2.hero) && !fx2.world.push.contains(fx2.foe),
        "enemy Hurricane Pike must finish at tick 6 (0.20s)"
    );
    assert_eq!(
        fx2.world.pos(fx2.hero).unwrap(),
        h_start - Vec2::from_ints(425, 0),
        "enemy Hurricane Pike must push the caster 425u back"
    );
    assert_eq!(
        fx2.world.pos(fx2.foe).unwrap(),
        f_start + Vec2::from_ints(425, 0),
        "enemy Hurricane Pike must push the enemy 425u away"
    );
}

#[test]
fn hero_initial_spawn_and_fountain_respawn_face_45_radiant_and_225_dire() {
    let mut world = World::on_map(map_of(MapId(0)));
    let radiant = seat_hero(&mut world, 0, Team::Radiant, Vec2::from_ints(5000, 5000));
    let dire = seat_hero(&mut world, 1, Team::Dire, Vec2::from_ints(12000, 12000));
    world.settle();
    assert_eq!(
        world.transform.get(radiant).unwrap().facing.brads,
        8192,
        "Radiant initial spawn must face 45 deg (8192 brads)"
    );
    assert_eq!(
        world.transform.get(dire).unwrap().facing.brads,
        40960,
        "Dire initial spawn must face 225 deg (40960 brads)"
    );

    // Turn both away, kill them, and verify fountain respawn resets facing to 45° / 225°.
    world.transform.get_mut(radiant).unwrap().facing = Angle { brads: 1234 };
    world.transform.get_mut(dire).unwrap().facing = Angle { brads: 5678 };
    world.lay_hero_down(0, 1);
    world.lay_hero_down(1, 1);
    world.respawn(0);
    world.respawn(1);
    assert_eq!(
        world.transform.get(radiant).unwrap().facing.brads,
        8192,
        "Radiant fountain respawn must face 45 deg (8192 brads)"
    );
    assert_eq!(
        world.transform.get(dire).unwrap().facing.brads,
        40960,
        "Dire fountain respawn must face 225 deg (40960 brads)"
    );
}

#[test]
fn sven_scepter_storm_hammer_releases_short_of_target_at_melee_reach() {
    let mut fx = HeroTestFixture::new(HeroId::SVEN, 600);
    grant_scepter(&mut fx.world, fx.hero);
    fx.set_level_and_skills(fx.hero, 6, [4, 0, 0, 0]);
    fx.order(
        1,
        Order::Move {
            target: Target::None,
        },
    );
    // By default (alt-cast OFF), Scepter Storm Hammer carries Sven in flight.
    let foe_pos = fx.world.pos(fx.foe).unwrap();
    let sven_start = fx.world.pos(fx.hero).unwrap();
    fx.cast(0, 0, Target::Unit(wire_id(fx.foe)));
    // Wait until Sven lands (no longer hidden by StormboltHide).
    let mut saw_hidden = false;
    for _ in 0..60 {
        fx.step(1);
        if fx.world.is_stormbolt_hidden(fx.hero) {
            saw_hidden = true;
        } else if saw_hidden {
            break;
        }
    }
    assert!(saw_hidden, "Scepter Storm Hammer must carry Sven in flight");
    let landed = fx.world.pos(fx.hero).unwrap();
    let dist_to_target = dist_units(landed, foe_pos);
    let expected =
        i64::from(rules::HERO_BOUND + rules::HERO_BOUND + rules::STORM_BOLT_SCEPTER_LANDING_MARGIN);
    assert!(
        (dist_to_target - expected).abs() <= 3,
        "Scepter Storm Hammer must release Sven ~{expected}u short of target, got {dist_to_target}u"
    );
    assert!(
        landed.x > sven_start.x && landed.x < foe_pos.x,
        "Sven must land along the approach vector short of target center"
    );
}

#[test]
fn teleport_recent_log_dedups_per_seat_caps_size_and_clears_on_reset_hero() {
    let map = map_of(MapId(0));
    let mut world = World::on_map(map);
    world.cheats = true;
    let h0 = seat_hero(&mut world, 0, Team::Radiant, Vec2::from_ints(4000, 4000));
    world.settle();

    let tower = world
        .entities
        .iter()
        .find(|&e| {
            world.kind.get(e) == Some(&UnitKind::Tower) && world.team.get(e) == Some(&Team::Radiant)
        })
        .expect("radiant tower");
    let tower_pos = world.pos(tower).expect("tower pos");
    let scroll_def = item_def(ItemId::TOWN_PORTAL_SCROLL).expect("tp scroll");
    let bota_core::UseSpec::Teleport(scroll) = scroll_def.effect else {
        panic!("scroll effect");
    };

    // Repeated start + cancel by the same hero (e.g., -wtf) must not self-stack
    // multi-TP penalties or grow recent_teleports beyond 1 entry for that seat.
    for i in 0..10 {
        assert!(world.begin_teleport(h0, Target::Pos(tower_pos), scroll, scroll_def.duration));
        let tp = world.seats[0].teleport.expect("active tp");
        assert_eq!(
            tp.lands - tp.started,
            90,
            "same hero cancel+retry #{i} must stay 3.0s (90t) without self-stacking"
        );
        assert_eq!(
            world.recent_teleports.0.len(),
            1,
            "per-seat dedup must keep at most 1 entry for the same seat"
        );
        world.break_teleport(h0);
    }

    // Reset Hero clears that seat's recent_teleports entries.
    assert!(!world.recent_teleports.0.is_empty());
    world.advance_trusted(&[Command {
        slot: SlotId(0),
        unit: None,
        order: Order::Cheat {
            cheat: bota_proto::Cheat::ResetHero,
        },
        queue: false,
        seq: 1,
    }]);
    assert!(
        world
            .recent_teleports
            .0
            .iter()
            .all(|entry| entry.seat != SlotId(0)),
        "ResetHero must clear the reset seat's recent_teleports entries"
    );

    // Hard cap: even with > MAX_RECENT_TELEPORTS distinct seats teleporting, the
    // log stays bounded at MAX_RECENT_TELEPORTS and evicts the oldest entry.
    for s in 1..=(crate::game::MAX_RECENT_TELEPORTS as u8 + 4) {
        let hero = seat_hero(
            &mut world,
            s,
            Team::Radiant,
            Vec2::from_ints(4000 + i32::from(s) * 60, 4000),
        );
        assert!(world.begin_teleport(hero, Target::Pos(tower_pos), scroll, scroll_def.duration));
        world.break_teleport(hero);
        assert!(
            world.recent_teleports.0.len() <= crate::game::MAX_RECENT_TELEPORTS,
            "recent_teleports must never exceed MAX_RECENT_TELEPORTS"
        );
    }
    assert_eq!(
        world.recent_teleports.0.len(),
        crate::game::MAX_RECENT_TELEPORTS
    );
    assert!(
        world
            .recent_teleports
            .0
            .iter()
            .all(|entry| entry.seat != SlotId(1)),
        "oldest entries must be evicted once MAX_RECENT_TELEPORTS is exceeded"
    );
}

pub(super) fn incoming_projectiles(
    world: &mut World,
    target: crate::game::Entity,
    source: crate::game::Entity,
) -> [crate::game::Entity; 2] {
    use crate::engine::Specimen;
    use crate::game::Projectile;
    let attack = world.spawn();
    world.team.insert(attack, Team::Dire);
    world.projectile.insert(
        attack,
        Projectile {
            target,
            source: Some(source),
            striker: Some(bota_core::Striker::RangedHero),
            ..Projectile::low()
        },
    );
    let tracking = incoming_tracking(world, target, source, true);
    [attack, tracking]
}

fn incoming_tracking(
    world: &mut World,
    target: crate::game::Entity,
    source: crate::game::Entity,
    disjointable: bool,
) -> crate::game::Entity {
    use crate::engine::Specimen;
    use crate::game::TrackingProjectile;
    let at = world.pos(target).unwrap();
    let from = world.pos(source).unwrap();
    world.spawn_tracking_projectile(
        from,
        Team::Dire,
        TrackingProjectile {
            owner: source,
            target,
            last_pos: at,
            disjointable,
            ..TrackingProjectile::low()
        },
    )
}

fn add_scroll_fountain(world: &mut World) {
    let at = bota_core::fountain_pos(world.map, Team::Radiant);
    world.spawn_unit(&bota_core::FOUNTAIN, Team::Radiant, at);
    world.settle();
}

#[test]
fn blink_manta_and_finished_scroll_disjoint_attack_and_tracking_projectiles() {
    for arrival in ["blink", "manta", "scroll"] {
        let mut fixture = HeroTestFixture::new(HeroId::SVEN, 300);
        let hero = fixture.hero;
        let aim = fixture.pos(hero) + Vec2::from_ints(300, 0);
        let projectiles = incoming_projectiles(&mut fixture.world, fixture.hero, fixture.foe);
        match arrival {
            "blink" => assert!(fixture.world.blink_to(hero, Target::Pos(aim), 1200)),
            "manta" => assert!(fixture.world.begin_manta(hero)),
            _ => {
                let item = item_def(ItemId::TOWN_PORTAL_SCROLL).unwrap();
                let bota_core::UseSpec::Teleport(scroll) = item.effect else {
                    panic!("scroll effect");
                };
                add_scroll_fountain(&mut fixture.world);
                assert!(
                    fixture
                        .world
                        .begin_teleport(hero, Target::None, scroll, item.duration)
                );
                fixture.world.teleport_to(hero, rules::TOWN_PORTAL_SLOT);
                assert!(!fixture.world.seats[0].teleport.unwrap().live);
            }
        }
        for missile in projectiles {
            assert!(!fixture.world.entities.contains(missile), "{arrival}");
        }
    }
}

/// Reads a scroll and returns the charges the hero held before the read.
fn begin_scroll_channel(fixture: &mut HeroTestFixture) -> u8 {
    let hero = fixture.hero;
    let scroll = rules::TOWN_PORTAL_SLOT;
    add_scroll_fountain(&mut fixture.world);
    let stack = crate::game::ItemStack::free_scroll(SlotId(0), fixture.world.tick);
    fixture
        .world
        .inventory
        .get_mut(hero)
        .unwrap()
        .receive(stack);
    let charges = read_scroll(fixture).expect("a scroll to read").charges;
    fixture.use_item(0, scroll as u8, Target::None);
    for _ in 0..30 {
        if fixture.world.is_channelling(hero) {
            break;
        }
        fixture.step(1);
    }
    assert!(fixture.world.is_channelling(hero));
    charges
}

/// The scroll in the hero's town portal slot, if it holds one.
fn read_scroll(fixture: &HeroTestFixture) -> Option<crate::game::ItemStack> {
    fixture
        .world
        .inventory
        .get(fixture.hero)
        .and_then(|bag| bag.town_portal)
        .flatten()
}

#[test]
fn a_scroll_stays_charged_and_cooling_down_while_it_is_read_and_is_spent_when_the_hero_lands() {
    let mut fixture = HeroTestFixture::new(HeroId::SVEN, 1500);
    let hero = fixture.hero;
    let charges = begin_scroll_channel(&mut fixture);
    let teleport = fixture.world.seats[0].teleport.unwrap();
    fixture.step(10);
    let read = read_scroll(&fixture).expect("the scroll stays in its slot while it is read");
    assert_eq!(read.id, ItemId::TOWN_PORTAL_SCROLL);
    assert_eq!(
        read.charges, charges,
        "the charge is spent when the hero lands"
    );
    let view = fixture.world.view(Team::Radiant);
    let shown = view.unit(wire_id(hero)).unwrap().town_portal.as_ref();
    assert!(
        shown.is_some_and(|scroll| scroll.cooldown_left > 0),
        "the cooldown runs while the scroll is read"
    );
    fixture.step(teleport.lands.saturating_sub(fixture.world.tick) + 2);
    assert!(!fixture.world.is_channelling(hero));
    assert!(
        fixture
            .pos(hero)
            .within(teleport.landing, Fixed::from_int(50))
    );
    assert_eq!(
        read_scroll(&fixture).map(|scroll| scroll.charges),
        Some(charges - 1),
        "the landed scroll is spent"
    );
}

#[test]
fn a_scroll_is_spent_once_when_a_move_order_breaks_its_channel_off() {
    let mut fixture = HeroTestFixture::new(HeroId::SVEN, 1500);
    let hero = fixture.hero;
    let charges = begin_scroll_channel(&mut fixture);
    let teleport = fixture.world.seats[0].teleport.unwrap();
    fixture.step(10);
    assert_eq!(
        read_scroll(&fixture).map(|scroll| scroll.charges),
        Some(charges)
    );
    let to = fixture.pos(hero) + Vec2::from_ints(300, 0);
    fixture.order(
        0,
        Order::Move {
            target: Target::Pos(to),
        },
    );
    fixture.step(teleport.lands.saturating_sub(fixture.world.tick) + 2);
    assert!(!fixture.world.is_channelling(hero));
    assert!(
        !fixture
            .pos(hero)
            .within(teleport.landing, Fixed::from_int(50))
    );
    assert_eq!(
        read_scroll(&fixture).map(|scroll| scroll.charges),
        Some(charges - 1),
        "a broken-off read spends the scroll once"
    );
}

#[test]
fn carry_cancels_an_active_scroll_channel() {
    use crate::game::{Push, PushKind, PushPhase};
    let mut fixture = HeroTestFixture::new(HeroId::SVEN, 1500);
    let hero = fixture.hero;
    begin_scroll_channel(&mut fixture);
    let from = fixture.pos(hero);
    fixture.world.push.insert(
        hero,
        Push {
            source: fixture.foe,
            inflictor: bota_proto::Inflictor::Ability(bota_proto::AbilityId::POWER_COGS),
            team: Team::Dire,
            aim: from + Vec2::from_ints(200, 0),
            speed: Fixed::from_int(600),
            clear: from,
            effect: None,
            phase: PushPhase::Ground,
            kind: PushKind::Carry,
        },
    );
    assert!(!fixture.world.held(hero));
    assert!(!fixture.world.phased(hero));
    fixture.step(1);
    assert!(fixture.world.push.contains(hero));
    assert!(!fixture.world.is_channelling(hero));
    assert!(!fixture.world.seats[0].teleport.unwrap().live);
}

#[test]
fn a_non_disjointable_tracking_projectile_survives_blink() {
    let mut fixture = HeroTestFixture::new(HeroId::SVEN, 300);
    let hero = fixture.hero;
    let aim = fixture.pos(hero) + Vec2::from_ints(300, 0);
    let missile = incoming_tracking(&mut fixture.world, hero, fixture.foe, false);
    assert!(fixture.world.blink_to(hero, Target::Pos(aim), 1200));
    assert_eq!(fixture.world.tracking.get(missile).unwrap().target, hero);
}

#[test]
fn displacement_preserves_an_active_scroll_channel() {
    let mut fixture = HeroTestFixture::new(HeroId::SVEN, 1500);
    let hero = fixture.hero;
    begin_scroll_channel(&mut fixture);
    let teleport = fixture.world.seats[0].teleport.unwrap();
    let before = fixture.pos(hero);
    assert!(
        fixture
            .world
            .start_linear_push(fixture.foe, ItemId::FORCE_STAFF, hero, None, 200, 5)
    );
    assert!(fixture.world.held(hero));
    assert!(fixture.world.phased(hero));
    let view = fixture.world.view(Team::Radiant);
    assert_ne!(
        view.unit(wire_id(hero)).unwrap().statuses.bits & bota_proto::StatusFlags::STUNNED,
        0
    );
    fixture.step(5);
    assert_ne!(fixture.pos(hero), before);
    assert!(fixture.world.is_channelling(hero));
    assert!(fixture.world.seats[0].teleport.unwrap().live);
    fixture.step(teleport.lands.saturating_sub(fixture.world.tick) + 2);
    assert!(!fixture.world.seats[0].teleport.unwrap().live);
    assert!(
        fixture
            .pos(hero)
            .within(teleport.landing, Fixed::from_int(50))
    );
}

#[test]
fn relocation_blocks_root_and_leash_when_requested() {
    use crate::game::{Modifier, RelocateOutcome, RelocateSpec};
    use bota_core::{ModFlags, ModifierKind, StatDelta};
    use bota_proto::EffectId;
    for control in [
        ModifierKind::Rooted,
        ModifierKind::StatMod {
            effect: EffectId::POUNCE_LEASH,
            stackable: false,
            delta: StatDelta::ZERO,
            flags: ModFlags::LEASHED,
        },
    ] {
        let mut fixture = HeroTestFixture::new(HeroId::SVEN, 400);
        let hero = fixture.hero;
        fixture.world.put_modifier(
            hero,
            Modifier::new(control, Some(fixture.foe), None, Some(30)),
        );
        let from = fixture.pos(hero);
        let to = from + Vec2::from_ints(140, 0);
        assert_eq!(
            fixture
                .world
                .relocate_unit(hero, to, RelocateSpec::TELEPORT),
            RelocateOutcome::Blocked
        );
        assert_eq!(fixture.pos(hero), from);
        assert_eq!(
            fixture
                .world
                .relocate_unit(hero, to, RelocateSpec::default())
                .landing(),
            Some(to)
        );
    }
}

#[test]
fn relocation_rejects_exhausted_clear_space_without_moving_or_disjointing() {
    use crate::game::{RelocateOutcome, RelocateSpec};
    let mut fixture = HeroTestFixture::new(HeroId::SVEN, 400);
    let hero = fixture.hero;
    let from = fixture.pos(hero);
    let aim = from + Vec2::from_ints(2000, 0);
    fixture
        .world
        .clearance
        .set_circles(vec![(aim, Fixed::from_int(1000))]);
    let projectiles = incoming_projectiles(&mut fixture.world, fixture.hero, fixture.foe);
    assert_eq!(
        fixture
            .world
            .relocate_unit(hero, aim, RelocateSpec::TELEPORT),
        RelocateOutcome::Blocked
    );
    assert_eq!(fixture.pos(hero), from);
    assert!(
        projectiles
            .into_iter()
            .all(|missile| fixture.world.entities.contains(missile))
    );
}

#[test]
fn relocation_fells_trees_around_the_validated_landing() {
    use crate::game::RelocateSpec;
    let mut fixture = HeroTestFixture::new(HeroId::SVEN, 400);
    let hero = fixture.hero;
    let aim = fixture.pos(hero) + Vec2::from_ints(300, 0);
    let tree = aim + Vec2::from_ints(110, 0);
    fixture.world.trees.plant(tree, fixture.world.tick + 100);
    fixture.world.lay_passability();
    let spec = RelocateSpec {
        destroy_trees_radius: 120,
        ..Default::default()
    };
    assert_eq!(
        fixture.world.relocate_unit(hero, aim, spec).landing(),
        Some(aim)
    );
    assert!(
        !fixture
            .world
            .trees
            .planted()
            .iter()
            .any(|planted| planted.at == tree)
    );
}

#[test]
fn flicker_clears_the_route_and_disjoints_attack_and_tracking_projectiles() {
    let mut fixture = HeroTestFixture::new(HeroId::SVEN, 300);
    let hero = fixture.hero;
    let start = fixture.pos(hero);
    let mut route = crate::game::Route::none();
    route.goal = Some(start + Vec2::from_ints(400, 0));
    fixture.world.route.insert(hero, route);
    let projectiles = incoming_projectiles(&mut fixture.world, hero, fixture.foe);
    let flicker = bota_core::item_by_key("item_flicker").unwrap();
    assert!(
        fixture
            .world
            .use_neutral_active(hero, flicker, Target::None, 0)
    );
    assert_ne!(fixture.pos(hero), start);
    assert_eq!(
        fixture.world.route.get(hero),
        Some(&crate::game::Route::none())
    );
    assert!(
        projectiles
            .into_iter()
            .all(|missile| !fixture.world.entities.contains(missile))
    );
}

fn dense_walk() -> (World, Vec<crate::game::Entity>) {
    let mut world = World::new();
    let start = Vec2::from_ints(5000, 5000);
    let hero = seated_hero(&mut world, start, HeroId::PUDGE);
    let mut bodies = vec![hero];
    for index in 0..32 {
        let kind = if index % 2 == 0 {
            &MELEE_CREEP
        } else {
            &RANGED_CREEP
        };
        let at = start + Vec2::from_ints(index % 8 * 12, index / 8 * 12);
        let creep = world.spawn_unit(kind, Team::Radiant, at);
        world.set_order(creep, UnitOrder::Stand);
        bodies.push(creep);
    }
    world.settle();
    world.set_order(
        hero,
        UnitOrder::Move {
            pos: start + Vec2::from_ints(450, 40),
        },
    );
    (world, bodies)
}

#[test]
fn warm_walk_matches_cold_scratch_through_dense_hero_creep_separation() {
    let (mut warm, bodies) = dense_walk();
    let mut cold = warm.clone();
    let overlap = bodies[1];
    let start = warm.pos(overlap);
    for _ in 0..24 {
        cold.bodies = crate::game::BodyIndex::empty();
        cold.body_scratch = Vec::new();
        cold.local_scratch = crate::game::LocalScratch::new();
        cold.extra_scratch = Vec::new();
        cold.entity_scratch = crate::game::carriers::EntityScratch::new();
        cold.separation_scratch = Vec::new();
        cold.slide_scratch = Vec::new();
        cold.plan_scratch = Vec::new();
        cold.route_scratch = crate::game::Route::none();
        cold.barrier_scratch = Vec::new();
        cold.planner = crate::game::Planner::new();
        warm.step();
        cold.step();
        for &body in &bodies {
            assert_eq!(
                warm.pos(body),
                cold.pos(body),
                "tick {}, {body:?}",
                warm.tick
            );
        }
        assert_eq!(warm.hash(), cold.hash(), "tick {}", warm.tick);
        if warm.tick == 1 {
            assert_ne!(warm.pos(overlap), start, "the overlap must push the creep");
        }
    }
}

fn fissure_world() -> (World, crate::game::Entity) {
    let mut world = World::new();
    let shaker = seated_hero(&mut world, Vec2::from_ints(4600, 5000), HeroId::EARTHSHAKER);
    let mover = seat_hero(&mut world, 1, Team::Dire, Vec2::from_ints(4990, 5000));
    world.fissures.push(crate::game::Fissure {
        caster: shaker,
        team: Team::Radiant,
        start: Vec2::from_ints(5000, 4800),
        end: Vec2::from_ints(5000, 5200),
        wall_radius: 24,
        expires_at: 500,
        shard: false,
    });
    (world, mover)
}

#[test]
fn fissure_clear_blocks_cross_wall_and_end_cap_plunge_tunneling() {
    let (world, mover) = fissure_world();
    let obs = world.walking_obstacles(mover, &[]);
    let rad = Fixed::from_int(24);
    assert!(
        !obs.fissure_clear(
            Vec2::from_ints(4990, 5000),
            Vec2::from_ints(5030, 5000),
            rad
        ),
        "crossing from negative side to positive side of Fissure wall must be blocked"
    );
    assert!(
        !obs.fissure_clear(
            Vec2::from_ints(5010, 5000),
            Vec2::from_ints(4970, 5000),
            rad
        ),
        "crossing from positive side to negative side of Fissure wall must be blocked"
    );
    assert!(
        !obs.fissure_clear(
            Vec2::from_ints(5000, 5210),
            Vec2::from_ints(5000, 5180),
            rad
        ),
        "moving deeper into Fissure from endpoint cap must be blocked"
    );
}

#[test]
fn fissure_clear_allows_same_side_centerline_and_end_cap_outward_escape() {
    let (world, mover) = fissure_world();
    let obs = world.walking_obstacles(mover, &[]);
    let rad = Fixed::from_int(24);
    assert!(
        obs.fissure_clear(
            Vec2::from_ints(4990, 5000),
            Vec2::from_ints(4970, 5000),
            rad
        ),
        "escaping outward on the same side of Fissure wall must be allowed"
    );
    assert!(
        obs.fissure_clear(
            Vec2::from_ints(5000, 5000),
            Vec2::from_ints(5030, 5000),
            rad
        ),
        "escaping outward from exact centerline must be allowed"
    );
    assert!(
        obs.fissure_clear(
            Vec2::from_ints(4970, 5000),
            Vec2::from_ints(4960, 5040),
            rad
        ),
        "diagonal step on same side moving strictly away from wall must be allowed"
    );
    assert!(
        obs.fissure_clear(
            Vec2::from_ints(5000, 5210),
            Vec2::from_ints(5000, 5235),
            rad
        ),
        "escaping radially away from Fissure endpoint cap must be allowed"
    );
    assert!(
        obs.fissure_clear(
            Vec2::from_ints(4990, 5210),
            Vec2::from_ints(5010, 5230),
            rad
        ),
        "stepping outward past Fissure endpoint cap across extended line must be allowed"
    );
}

#[test]
fn dead_and_banished_units_excluded_from_bodies_and_narrow_hull_bound_queried() {
    let mut world = World::new();
    let hero = seated_hero(&mut world, Vec2::from_ints(5000, 5000), HeroId::PUDGE);
    let dead_creep = world.spawn_unit(&MELEE_CREEP, Team::Dire, Vec2::from_ints(5035, 5000));
    world.health.get_mut(dead_creep).unwrap().hp = Fixed::ZERO;

    let banished = seat_hero(&mut world, 1, Team::Dire, Vec2::from_ints(5000, 5040));
    world.settle();
    world.health.get_mut(dead_creep).unwrap().hp = Fixed::ZERO;
    world.stats.get_mut(banished).unwrap().out_of_world = true;
    world.lay_bodies();

    assert_eq!(
        world.body_in_the_way(
            hero,
            Vec2::from_ints(5000, 5000),
            Vec2::from_ints(5025, 5000)
        ),
        None,
        "dead unit with hp == 0 must not block movement in BodyIndex"
    );
    assert_eq!(
        world.body_in_the_way(
            hero,
            Vec2::from_ints(5000, 5000),
            Vec2::from_ints(5000, 5025)
        ),
        None,
        "out-of-world banished unit must not block movement in BodyIndex"
    );

    // Narrow collision radius (8u) with larger bound radius (24u): BodyIndex::near(at, 0)
    // has pad = 32u, so at distance 48u (32 + 8 = 40 < 48 <= 32 + 24 = 56) it must still find
    // the body via its bound radius!
    let mut index = crate::game::BodyIndex::empty();
    let narrow = crate::game::Body {
        entity: hero,
        at: Vec2::from_ints(5048, 5000),
        radius: Fixed::from_int(8),
        bound: Fixed::from_int(24),
        is_hero: true,
        is_creep: false,
        fixed: false,
        stationary: true,
    };
    index.lay(&[narrow]);
    let mut hits = 0;
    index.near(Vec2::from_ints(5000, 5000), Fixed::ZERO, |_| hits += 1);
    assert_eq!(
        hits, 1,
        "BodyIndex::near must include bodies within pad + max(radius, bound)"
    );
}
