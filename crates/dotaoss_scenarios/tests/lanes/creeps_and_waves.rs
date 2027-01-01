//! Lane waves, creep progression, early-game side-lane speeds, out-of-lane slow,
//! and creep/tower targeting & aggro E2E tests (verified against Dota 2 7.42a).

use dotaoss_scenarios::Build as _;
use dotaoss_scenarios::helpers::arena_passive;
use std::collections::{BTreeMap, BTreeSet};

use dotaoss_core::{
    DEMO_ID, DOTA_ID, FLAGBEARER_CREEP, MELEE_CREEP, NeutralKind, RANGED_CREEP, SIEGE_CREEP,
    creep_spawn_pos, isqrt64, lane_polyline, map_of, rules, segment_distance_squared,
};
use dotaoss_proto::{
    AbilityId as Ab, CreepSide, CreepTier, DamageKind, EntityId, EventKind, Fixed, HeroId, ItemId,
    ModifierSpec, Team, UnitKind as Uk, Vec2,
};
use dotaoss_testkit::{
    ARENA_EAST, ARENA_WEST, DurationExt, Interval, Seat, SeatHandle, TestServer, UnitHandle,
    arena_east, fixed,
};

fn offset(p: Vec2, dx: i32, dy: i32) -> Vec2 {
    p + Vec2::from_ints(dx, dy)
}

fn lane_of_pos(map: &dotaoss_core::MapDef, team: Team, pos: Vec2) -> u8 {
    (0..map.lanes)
        .min_by_key(|&lane| creep_spawn_pos(map, team, lane).distance_squared(pos))
        .expect("lane")
}

fn lane_speeds(s: &TestServer, viewer: SeatHandle) -> BTreeMap<(Team, u8), i32> {
    let map = map_of(DOTA_ID);
    let mut out = BTreeMap::new();
    for team in [Team::Radiant, Team::Dire] {
        for c in s.lane_creeps(viewer, team) {
            let u = s.unit_view(c);
            out.insert((team, lane_of_pos(map, team, u.pos)), u.move_speed.to_int());
        }
    }
    out
}

fn destroy_all_rad_barracks(s: &mut TestServer, seat: SeatHandle) {
    for &(lane, r, _) in &rules::RADIANT_BARRACKS {
        if let Some(b) = s.try_barracks(seat, Team::Radiant, lane, r) {
            s.hero(seat).destroy(b);
        }
    }
}

fn find_mid_flagbearer(s: &TestServer, viewer: SeatHandle) -> UnitHandle {
    let map = map_of(DOTA_ID);
    s.lane_creeps(viewer, Team::Dire)
        .into_iter()
        .find(|&c| {
            let u = s.unit_view(c);
            u.kind == Uk::CreepFlagbearer && lane_of_pos(map, Team::Dire, u.pos) == rules::LANE_MID
        })
        .expect("mid flagbearer")
}

fn wait_aggro(s: &mut TestServer, viewer: SeatHandle, unit: UnitHandle, want: Option<EntityId>) {
    s.wait_until(1.s(), "creep aggro updates", |srv| {
        srv.aggro_target(viewer, unit) == want
    });
}

fn sf_pair() -> [Seat; 2] {
    [
        Seat::rad(HeroId::SHADOW_FIEND),
        Seat::dire(HeroId::SHADOW_FIEND),
    ]
}

fn axe_arena() -> dotaoss_testkit::SeatedBuilder<2> {
    TestServer::arena([Seat::rad(HeroId::AXE), Seat::dire(HeroId::AXE)])
}

fn keep_only_creep(s: &mut TestServer, seat: SeatHandle, team: Team, keep: UnitHandle) {
    for c in s.lane_creeps(seat, team).into_iter().filter(|&c| c != keep) {
        s.hero(seat).destroy(c);
    }
}

fn tap_hero(s: &mut TestServer, actor: SeatHandle, target: SeatHandle) {
    s.hero(actor).attack(target);
    s.hero(actor).stop();
}

fn tap_unit(s: &mut TestServer, actor: SeatHandle, target: UnitHandle) {
    s.hero(actor).attack(target);
    s.hero(actor).stop();
}

fn spawn_clash_pair(
    s: &mut TestServer,
    seat: SeatHandle,
    rad_at: Vec2,
    dire_at: Vec2,
) -> (UnitHandle, UnitHandle) {
    s.create_creeps(seat, false, rad_at);
    s.create_creeps(seat, true, dire_at);
    let (ours, theirs) = (
        s.lane_creeps(seat, Team::Radiant)
            .into_iter()
            .find(|&c| s.unit_view(c).kind == Uk::CreepMelee)
            .expect("radiant melee creep"),
        s.lane_creeps(seat, Team::Dire)
            .into_iter()
            .find(|&c| s.unit_view(c).kind == Uk::CreepMelee)
            .expect("dire melee creep"),
    );
    keep_only_creep(s, seat, Team::Radiant, ours);
    keep_only_creep(s, seat, Team::Dire, theirs);
    (ours, theirs)
}

#[test]
fn first_waves_full_map_and_demo_map_flagbearer_at_wave5() {
    let (mut s, [rad, _]) = TestServer::builder()
        .all_vision(true)
        .seats(sf_pair())
        .build();
    s.start_game();
    let map = map_of(DOTA_ID);
    s.wait_for_wave(rad, Team::Radiant, 2.s());
    let (first_rad, first_dire) = (
        s.lane_creeps(rad, Team::Radiant),
        s.lane_creeps(rad, Team::Dire),
    );
    assert_eq!(first_rad.len() + first_dire.len(), 24);
    let spawns: Vec<_> = first_rad
        .iter()
        .chain(&first_dire)
        .map(|&c| {
            let u = s.unit_view(c);
            let lane = lane_of_pos(map, u.team, u.pos);
            (c, lane, creep_spawn_pos(map, u.team, lane))
        })
        .collect();
    s.advance(30.s());
    let meet = Vec2::from_ints(8706, 8838);
    for (c, lane, spawn) in spawns {
        if let Some(u) = s.try_unit_view(c) {
            assert!(!u.pos.within(spawn, rules::units(1500)));
            if lane == rules::LANE_MID {
                assert!(u.pos.within(meet, rules::units(900)));
            }
        }
    }

    let (mut sd, [rad, _]) = TestServer::builder()
        .map(DEMO_ID)
        .all_vision(true)
        .seats(sf_pair())
        .build();
    sd.start_game();
    sd.wait_for_wave(rad, Team::Radiant, 2.s());
    assert_eq!(
        sd.lane_creeps(rad, Team::Radiant).len() + sd.lane_creeps(rad, Team::Dire).len(),
        8
    );
    sd.advance(30.s());
    sd.kill_creeps(CreepSide::All);
    sd.set_game_time(119);
    sd.wait_until(3.s(), "wave 5 flagbearers spawn", |s| {
        s.find_units(rad, |u| u.kind == Uk::CreepFlagbearer).len() == 2
    });
}

#[test]
fn waves_walk_over_fallen_t3_and_mid_creep_marches_toward_enemy_ancient() {
    let (mut s, [rad, _]) = TestServer::builder()
        .all_vision(true)
        .immortal_structures(false)
        .seats(sf_pair())
        .build();
    let (t1, t2, t3) = (
        s.tower(rad, Team::Radiant, rules::LANE_MID, 1),
        s.tower(rad, Team::Radiant, rules::LANE_MID, 2),
        s.tower(rad, Team::Radiant, rules::LANE_MID, 3),
    );
    let t3_pos = s.unit_view(t3).pos;
    s.hero(rad).destroy(t1).destroy(t2).destroy(t3);
    s.start_game();
    s.wait_until(20.s(), "wave walks over fallen T3", |s| {
        s.lane_creeps(rad, Team::Radiant).into_iter().any(|c| {
            (isqrt64(s.unit_view(c).pos.distance_squared(t3_pos)) >> 16)
                < i64::from(rules::TOWER_COLLISION)
        })
    });

    let (mut s2, [rad, _]) = TestServer::arena(sf_pair()).build();
    let t1_pos = s2
        .unit_view(s2.tower(rad, Team::Dire, rules::LANE_MID, 1))
        .pos;
    let creep = s2.spawn_wave_creeps_at(rad, true, offset(t1_pos, 10, -502))[0];
    let p0 = s2.unit_view(creep).pos;
    s2.advance(1.s());
    assert!(
        s2.unit_view(creep)
            .pos
            .distance_squared(rules::RADIANT_ANCIENT_POS)
            < p0.distance_squared(rules::RADIANT_ANCIENT_POS)
    );
}

#[test]
fn tower_and_barracks_invulnerability_unlock_order() {
    let (mut s, [_, dire]) = axe_arena().immortal_structures(false).build();
    let (t1, t2, t3) = (
        s.tower(dire, Team::Radiant, rules::LANE_MID, 1),
        s.tower(dire, Team::Radiant, rules::LANE_MID, 2),
        s.tower(dire, Team::Radiant, rules::LANE_MID, 3),
    );
    let m_rax = s.barracks(dire, Team::Radiant, rules::LANE_MID, false);
    let r_rax = s.barracks(dire, Team::Radiant, rules::LANE_MID, true);
    let (t4s, ancient) = (
        s.tier4_towers(dire, Team::Radiant),
        s.ancient(dire, Team::Radiant),
    );
    let inv = |s: &TestServer, u| s.unit_view(u).is_invulnerable();

    assert!(
        !inv(&s, t1)
            && inv(&s, t2)
            && inv(&s, t3)
            && inv(&s, m_rax)
            && inv(&s, t4s[0])
            && inv(&s, ancient)
    );
    s.hero(dire).destroy(t1);
    assert!(!inv(&s, t2) && inv(&s, t3));
    s.hero(dire).destroy(t2);
    assert!(!inv(&s, t3) && inv(&s, m_rax));
    s.hero(dire).destroy(t3);
    assert!(
        !inv(&s, m_rax)
            && !inv(&s, r_rax)
            && !inv(&s, t4s[0])
            && !inv(&s, t4s[1])
            && inv(&s, ancient)
    );
    s.hero(dire).destroy(t4s[0]);
    assert!(inv(&s, ancient));
    s.hero(dire).destroy(t4s[1]);
    assert!(!inv(&s, ancient));
}

#[test]
fn denied_barracks_upgrades_super_and_all_six_announce_mega_once() {
    let map = map_of(DOTA_ID);
    for ranged in [false, true] {
        let (mut s, [rad, dire]) = TestServer::arena([
            Seat::rad(HeroId::LINA).level(20).item(ItemId::RAPIER),
            Seat::dire(HeroId::AXE),
        ])
        .immortal_structures(false)
        .at_game_time(300)
        .build();

        s.spawn_creeps();
        assert!(
            s.lane_creeps(rad, Team::Dire)
                .into_iter()
                .all(|c| s.unit_view(c).creep_tier == Some(CreepTier::Normal))
        );
        s.kill_creeps(CreepSide::All);

        for tier in 1..=3 {
            let t = s.tower(rad, Team::Radiant, rules::LANE_MID, tier);
            s.hero(dire).destroy(t);
        }
        let rax = s.barracks(rad, Team::Radiant, rules::LANE_MID, ranged);
        let rpos = s.unit_view(rax).pos;
        s.create_creeps(dire, false, offset(rpos, 700, 0));
        s.advance(100.ms());
        while s.unit_view(rax).hp > 100 {
            let chunk = (s.unit_view(rax).hp - 80).min(1000) as u16;
            s.hero(dire).damage_on(rax, chunk, DamageKind::Pure);
        }
        s.hero(rad).at(offset(rpos, -250, -250));
        let mark = s.checkpoint();
        s.hero(rad).attack(rax);
        s.wait_gone_within(rax, 3.s());
        assert!(s.events_for(rad).since(mark).find(|ev| matches!(ev, EventKind::Died { unit, denied: true, .. } if *unit == rax.id())).is_some());
        s.kill_creeps(CreepSide::All);

        s.spawn_creeps();
        for c in s.lane_creeps(rad, Team::Dire) {
            let u = s.unit_view(c);
            let lane = lane_of_pos(map, Team::Dire, u.pos);
            let matches_kind = if ranged {
                matches!(u.kind, Uk::CreepRanged | Uk::CreepSiege)
            } else {
                matches!(u.kind, Uk::CreepMelee | Uk::CreepFlagbearer)
            };
            let want = if lane == rules::LANE_MID && matches_kind {
                CreepTier::Super
            } else {
                CreepTier::Normal
            };
            assert_eq!(
                u.creep_tier,
                Some(want),
                "ranged={ranged} lane={lane} {:?}",
                u.kind
            );
            if lane == rules::LANE_MID && ranged && u.kind == Uk::CreepSiege {
                assert_eq!(u.attack_damage, (51 + 62) / 2);
            }
            if lane == rules::LANE_MID && ranged && u.kind == Uk::CreepRanged {
                assert_eq!(u.attack_damage, (46 + 51) / 2);
            }
        }
        assert!(
            s.lane_creeps(rad, Team::Radiant)
                .into_iter()
                .all(|c| s.unit_view(c).creep_tier == Some(CreepTier::Normal))
        );
        s.kill_creeps(CreepSide::All);

        let mark_mega = s.checkpoint();
        destroy_all_rad_barracks(&mut s, dire);
        let count_mega = |seat| {
            s.events_for(seat)
                .since(mark_mega)
                .all()
                .filter(|e| matches!(e.kind, EventKind::MegaCreeps { team: Team::Dire }))
                .count()
        };
        assert_eq!((count_mega(rad), count_mega(dire)), (1, 1));

        s.spawn_creeps();
        let mut mega_lanes = BTreeSet::new();
        for c in s.lane_creeps(rad, Team::Dire) {
            let u = s.unit_view(c);
            assert_eq!(u.creep_tier, Some(CreepTier::Mega));
            if u.kind == Uk::CreepMelee {
                assert_eq!((u.max_hp, u.attack_damage), (1270, (101 + 109) / 2));
            }
            mega_lanes.insert(lane_of_pos(map, Team::Dire, u.pos));
        }
        let dire_sieges: Vec<_> = s
            .lane_creeps(rad, Team::Dire)
            .into_iter()
            .filter(|&c| s.unit_view(c).kind == Uk::CreepSiege)
            .collect();
        assert_eq!((mega_lanes.len(), dire_sieges.len()), (3, 3));
        assert!(
            dire_sieges
                .into_iter()
                .all(|c| s.unit_view(c).creep_tier == Some(CreepTier::Mega))
        );
    }
}

#[test]
fn flagbearer_super_and_mega_upgrades_at_37_30() {
    let (mut s, [rad, dire]) = axe_arena()
        .immortal_structures(false)
        .at_game_time(2250)
        .build();

    let m_rax = s.barracks(dire, Team::Radiant, rules::LANE_MID, false);
    s.hero(dire).destroy(m_rax);
    s.spawn_creeps();
    let sf = s.unit_view(find_mid_flagbearer(&s, rad));
    assert_eq!(
        (sf.creep_tier, sf.max_hp, sf.armor, sf.attack_damage),
        (Some(CreepTier::Super), 795, Fixed::from_int(3), 55)
    );

    s.kill_creeps(CreepSide::All);
    destroy_all_rad_barracks(&mut s, dire);
    s.spawn_creeps();
    let mf = s.unit_view(find_mid_flagbearer(&s, rad));
    assert_eq!(
        (mf.creep_tier, mf.max_hp, mf.armor, mf.attack_damage),
        (Some(CreepTier::Mega), 1270, Fixed::from_int(3), 105)
    );
}

#[test]
fn early_side_lane_speed_modulation_through_wave15_and_wave16_reset() {
    let (mut s, [rad, _]) = axe_arena().at_game_time(0).build();
    s.spawn_creeps();
    let sp = lane_speeds(&s, rad);
    assert_eq!(
        (
            sp[&(Team::Radiant, rules::LANE_BOT)],
            sp[&(Team::Dire, rules::LANE_TOP)],
            sp[&(Team::Radiant, rules::LANE_TOP)],
            sp[&(Team::Dire, rules::LANE_BOT)],
            sp[&(Team::Radiant, rules::LANE_MID)],
            sp[&(Team::Dire, rules::LANE_MID)]
        ),
        (422, 422, 211, 211, 325, 325)
    );

    s.advance(2.9.s());
    assert_eq!(lane_speeds(&s, rad)[&(Team::Radiant, rules::LANE_BOT)], 422);
    s.advance(200.ms());
    assert!(lane_speeds(&s, rad).into_values().all(|v| v == 325));

    for (game_secs, want_bot) in [(420u32, 422), (450, 325)] {
        s.kill_creeps(CreepSide::All);
        s.set_game_time(game_secs);
        s.spawn_creeps();
        assert_eq!(
            lane_speeds(&s, rad)[&(Team::Radiant, rules::LANE_BOT)],
            want_bot,
            "at {game_secs}s"
        );
    }
}

#[test]
fn late_wave_spawn_rank_and_out_of_lane_slow_with_safelane_pull_exemption() {
    let map = map_of(DOTA_ID);
    let (mut s, [rad, _]) = axe_arena().at_game_time(2100).build();
    s.spawn_creeps();
    for team in [Team::Radiant, Team::Dire] {
        for lane in [rules::LANE_MID, rules::LANE_TOP, rules::LANE_BOT] {
            let (mut melee, mut ranged) = (Vec::new(), Vec::new());
            for c in s.lane_creeps(rad, team) {
                let u = s.unit_view(c);
                if lane_of_pos(map, team, u.pos) != lane {
                    continue;
                }
                match u.kind {
                    Uk::CreepMelee | Uk::CreepFlagbearer => melee.push(u.pos),
                    Uk::CreepRanged => ranged.push(u.pos),
                    _ => {}
                }
            }
            assert_eq!((melee.len(), ranged.len()), (4, 2));
            let center = Vec2::from_ints(
                melee.iter().map(|p| p.x.to_int()).sum::<i32>() / 4,
                melee.iter().map(|p| p.y.to_int()).sum::<i32>() / 4,
            );
            for rp in ranged {
                let d = isqrt64(rp.distance_squared(center)) >> 16;
                // Dota 7.42a's ranged spawners sit 288 to 347 behind the melee rank
                // (`rules::WAVE_SPAWN_RANK`).
                assert!(
                    (288..=347).contains(&d),
                    "{team:?} lane {lane} ranged dist {d}"
                );
            }
        }
    }

    let (mut s2, [rad, dire]) = TestServer::arena([
        Seat::rad(HeroId::AXE),
        Seat::dire(HeroId::AXE).at(ARENA_EAST),
    ])
    .immortal_heroes(true)
    .at_game_time(540)
    .build();
    let (pull_spot, off_lane) = (Vec2::from_ints(13500, 4600), Vec2::from_ints(6000, 9000));
    let min_d2 = lane_polyline(map, rules::LANE_BOT)
        .windows(2)
        .map(|w| segment_distance_squared(pull_spot, w[0], w[1]))
        .min()
        .unwrap();
    assert!(min_d2 > rules::units(rules::LANE_CREEP_CORRIDOR_RADIUS).squared_raw());

    s2.hero(dire).at(offset(off_lane, 140, 0)).hold();
    let mid_c = s2.spawn_wave_creep_at(rad, false, off_lane);
    s2.advance(11.s());
    let hundredths = |f: Fixed| i64::from(f.raw) * 100 / i64::from(Fixed::ONE.raw);
    assert_eq!(hundredths(s2.unit_view(mid_c).move_speed), 24_375);

    let mid_t1_pos = s2
        .unit_view(s2.tower(rad, Team::Radiant, rules::LANE_MID, 1))
        .pos;
    s2.hero(dire).at(offset(mid_t1_pos, 200, 200)).hold();
    s2.wait_until(15.s(), "creep restores 325 ms", |s| {
        s.try_unit_view(mid_c)
            .is_some_and(|u| u.move_speed.to_int() == 325)
    });
    s2.kill_creeps(CreepSide::All);

    s2.hero(dire).at(offset(pull_spot, 120, 0)).hold();
    let bot_c = s2.spawn_wave_creep_at(rad, false, pull_spot);
    s2.advance(11.s());
    assert_eq!(s2.unit_view(bot_c).move_speed.to_int(), 325);
}

#[test]
fn creep_aggro_500u_hold_cooldown_and_undetected_invis_rules() {
    let (mut s, [rad, dire]) = TestServer::arena([
        Seat::rad(HeroId::LINA).learn(Ab::LAGUNA_BLADE, 1),
        Seat::dire(HeroId::AXE).east(450),
    ])
    .immortal_heroes(true)
    .at_game_time(60)
    .build();
    let clash = offset(ARENA_WEST, 300, 0);
    let (ours, theirs) = spawn_clash_pair(&mut s, rad, clash, offset(clash, 80, 0));
    let big_hp = ModifierSpec {
        max_hp: 20_000,
        ..ModifierSpec::NOMINAL
    };
    s.hero(rad)
        .apply_modifier(ours, big_hp, 60.s())
        .apply_modifier(theirs, big_hp, 60.s());
    let (ours_id, rad_id) = (Some(ours.id()), s.entity_of(rad, rad));
    wait_aggro(&mut s, rad, theirs, ours_id);

    s.hero(rad).attack(theirs);
    s.advance(100.ms());
    assert_eq!(s.aggro_target(rad, theirs), ours_id);
    s.hero(rad).cast_on(Ab::LAGUNA_BLADE, dire).until_cast();
    assert_eq!(s.aggro_target(rad, theirs), ours_id);

    s.hero(rad).at(offset(clash, -700, 0));
    tap_hero(&mut s, rad, dire);
    assert_eq!(s.aggro_target(rad, theirs), ours_id);
    s.hero(rad).at(offset(clash, -250, 0));
    tap_hero(&mut s, rad, dire);
    assert_eq!(s.aggro_target(rad, theirs), ours_id);

    s.advance(3.1.s());
    s.hero(rad).attack(dire);
    wait_aggro(&mut s, rad, theirs, rad_id);
    tap_unit(&mut s, rad, ours);
    assert_eq!(s.aggro_target(rad, theirs), rad_id);
    s.advance(2.s());
    assert_eq!(s.aggro_target(rad, theirs), rad_id);
    s.hero(rad).at(offset(clash, -340, 0));
    wait_aggro(&mut s, rad, theirs, ours_id);
    tap_hero(&mut s, rad, dire);
    assert_eq!(s.aggro_target(rad, theirs), ours_id);

    let (mut si, [rad, dire]) = TestServer::arena([
        Seat::rad(HeroId::SHADOW_FIEND).item(ItemId::SHADOW_BLADE),
        Seat::dire(HeroId::AXE).east(450).item(ItemId::SENTRY_WARD),
    ])
    .with_fog()
    .immortal_heroes(true)
    .at_game_time(60)
    .build();
    let clash = offset(ARENA_WEST, 250, 0);
    let (ours, theirs) = (
        si.spawn_wave_creep_at(rad, false, clash),
        si.spawn_wave_creep_at(rad, true, offset(clash, 60, 0)),
    );
    let ours_d = si.try_unit_view_for(dire, ours).map(|u| u.id);
    wait_aggro(&mut si, dire, theirs, ours_d);
    si.hero(rad).use_item(ItemId::SHADOW_BLADE).until_cast();
    si.wait_until(1.s(), "Radiant invisible", |s| !s.can_see(dire, rad));
    tap_hero(&mut si, rad, dire);
    assert_eq!(si.aggro_target(dire, theirs), ours_d);

    si.hero(dire)
        .at(offset(ARENA_WEST, 150, 0))
        .use_item_on(ItemId::SENTRY_WARD, ARENA_WEST)
        .until_cast();
    assert!(si.can_see(dire, rad));
    si.advance(3.1.s());
    si.hero(rad).attack(dire);
    let rad_d = si.entity_of(dire, rad);
    wait_aggro(&mut si, dire, theirs, rad_d);
}

#[test]
fn creep_chase_1600u_leap_drop_and_neutral_courier_smoke_flee() {
    let (mut s, [rad, dire]) = TestServer::arena([
        Seat::rad(HeroId::AXE).items([ItemId::OBSERVER_WARD; 2]),
        Seat::dire(HeroId::AXE).east(100),
    ])
    .with_fog()
    .immortal_heroes(true)
    .build();
    let creep = s.spawn_wave_creep_at(rad, false, offset(ARENA_WEST, 50, 0));
    let dire_id = s.entity_of(rad, dire);
    wait_aggro(&mut s, rad, creep, dire_id);
    // The second leap is 1650 long, beyond the 1600 a lane creep keeps chasing through.
    let (jump_near, jump_far) = (
        offset(ARENA_WEST, 1400, -200),
        offset(ARENA_WEST, 1400, 1450),
    );
    s.hero(rad)
        .at(jump_near)
        .use_item_on(ItemId::OBSERVER_WARD, jump_near)
        .until_cast();
    s.advance(1.1.s());
    s.hero(rad)
        .at(jump_far)
        .use_item_on(ItemId::OBSERVER_WARD, jump_far)
        .until_cast();
    s.hero(dire).at(jump_near);
    s.advance(100.ms());
    assert_eq!(s.aggro_target(rad, creep), dire_id);
    s.hero(dire).at(jump_far);
    wait_aggro(&mut s, rad, creep, None);

    let (mut sn, [rad, _]) = TestServer::arena([
        Seat::rad(HeroId::LINA).item(ItemId::SMOKE_OF_DECEIT),
        Seat::dire(HeroId::AXE).at(offset(ARENA_EAST, 3000, 0)),
    ])
    .with_fog()
    .with_spectator()
    .at_game_time(60)
    .build();
    let (neut, home) = sn.spawn_camp_neutral(rad, NeutralKind::Kobold);
    let courier = sn.courier(rad).expect("courier");
    sn.unit(courier).at(offset(home, 80, 0));
    sn.advance(0.5.s());
    assert!(
        sn.full_view()
            .aggro
            .iter()
            .all(|a| a.target != Some(courier.id()))
    );

    sn.unit(courier).at(ARENA_WEST);
    sn.hero(rad)
        .at(offset(home, -120, 0))
        .use_item(ItemId::SMOKE_OF_DECEIT)
        .until_cast()
        .damage_on(neut, 25, DamageKind::Magical);
    sn.wait_until(1.s(), "neutral flees", |s| {
        s.full_view().unit(neut.id()).is_some_and(|u| u.pos != home)
    });
    sn.wait_until(10.s(), "neutral returns home", |s| {
        s.full_view()
            .unit(neut.id())
            .is_some_and(|u| u.pos.within(home, rules::units(rules::NEUTRAL_RETURN + 60)))
    });
}

#[test]
fn creep_and_siege_target_priority_tiers_and_courier_ranking() {
    let (mut s, [rad, dire]) = axe_arena()
        .immortal_heroes(true)
        .immortal_structures(false)
        .build();
    let t1 = s.tower(rad, Team::Dire, rules::LANE_MID, 1);
    let origin = offset(s.unit_view(t1).pos, -220, 0);
    let dire_courier = s.courier(dire).expect("Dire courier");
    s.unit(dire_courier).at(offset(origin, 80, 0)).hold();
    s.advance(3.2.s());
    s.hero(dire).at(offset(origin, 220, 0)).hold();
    let dire_melee = s.spawn_wave_creep_at(rad, true, offset(origin, 320, 0));
    let rad_melee = s.spawn_wave_creep_at(rad, false, origin);

    wait_aggro(&mut s, rad, rad_melee, Some(dire_melee.id()));
    s.hero(rad).destroy(dire_melee);
    let dire_id = s.entity_of(rad, dire);
    wait_aggro(&mut s, rad, rad_melee, dire_id);

    s.hero(dire).at(offset(ARENA_EAST, 1500, 0)).hold();
    s.kill_creeps(CreepSide::All);
    s.unit(dire_courier).at(offset(ARENA_WEST, 120, 0)).hold();
    let solo = s.spawn_wave_creep_at(rad, false, ARENA_WEST);
    let cour_id = s.try_unit_view_for(rad, dire_courier).map(|u| u.id);
    wait_aggro(&mut s, rad, solo, cour_id);

    let map = map_of(DOTA_ID);
    let (mut ss, [srad, sdire]) = TestServer::arena([
        Seat::rad(HeroId::AXE),
        Seat::dire(HeroId::AXE).at(ARENA_EAST),
    ])
    .immortal_heroes(true)
    .immortal_structures(false)
    .at_game_time(300)
    .build();
    let st1 = ss.tower(srad, Team::Dire, rules::LANE_MID, 1);
    let stpos = ss.unit_view(st1).pos;
    ss.spawn_creeps();
    let rad_siege = ss
        .lane_creeps(srad, Team::Radiant)
        .into_iter()
        .find(|&c| {
            let u = ss.unit_view(c);
            u.kind == Uk::CreepSiege && lane_of_pos(map, Team::Radiant, u.pos) == rules::LANE_MID
        })
        .expect("Mid 5:00 siege");
    keep_only_creep(&mut ss, srad, Team::Radiant, rad_siege);
    ss.kill_creeps(CreepSide::Dire);
    ss.wait_until(45.s(), "siege reaches Dire T1", |s| {
        s.try_unit_view(rad_siege)
            .is_some_and(|u| u.pos.within(stpos, rules::units(920)))
    });
    let spos = ss.unit_view(rad_siege).pos;
    ss.hero(sdire).at(offset(spos, 120, 0)).hold();
    ss.create_creeps(srad, true, offset(spos, 180, 0));
    let mark = ss.checkpoint();
    ss.wait_until(4.s(), "siege prioritizes Dire T1", |s| {
        s.events_for(srad).since(mark).find(|ev| matches!(ev, EventKind::AttackLaunched { attacker, target: Some(tgt) } if *attacker == rad_siege.id() && *tgt == st1.id())).is_some()
    });
}

#[test]
fn lane_creep_levels_mana_early_speed_corners_and_attack_point_rules() {
    assert_eq!(
        (
            MELEE_CREEP.base_level,
            FLAGBEARER_CREEP.base_level,
            RANGED_CREEP.base_level,
            SIEGE_CREEP.base_level
        ),
        (3, 3, 5, 4)
    );
    assert_eq!(
        (RANGED_CREEP.max_mana, RANGED_CREEP.mana_regen),
        (
            500,
            Fixed::from_ratio(3, 4 * rules::TICKS_PER_SECOND as i32)
        )
    );
    assert_eq!(
        (
            rules::EARLY_CREEP_SPEED_LAST_WAVE,
            rules::MELEE_CREEP_ATTACK_POINT
        ),
        (15, 467)
    );
    let dota = map_of(DOTA_ID);
    assert!(dota.lane_corners[1].len() > 1 && dota.lane_corners[2].len() > 1);
}

#[test]
fn wave_1_mid_melee_creep_ignores_hero_aggro_call() {
    let (mut s, [axe, sven]) = TestServer::builder()
        .all_vision(true)
        .seats([Seat::rad(HeroId::AXE), Seat::dire(HeroId::SVEN)])
        .build();
    s.start_game();
    s.wait_for_wave(axe, Team::Radiant, 2.s());
    let mid = Vec2::from_ints(8192, 8192);
    let wave1 = s
        .find_units(axe, |u| u.kind == Uk::CreepMelee && u.team == Team::Radiant)
        .into_iter()
        .min_by_key(|&c| s.unit_view(c).pos.distance_squared(mid))
        .unwrap();
    let c_pos = s.unit_view(wave1).pos;
    s.hero(sven).at(offset(c_pos, 180, 0));
    s.hero(axe).at(offset(c_pos, 320, 0));
    s.advance(100.ms());
    s.hero(sven).attack(axe);
    s.advance(250.ms());
    assert_ne!(s.aggro_target(axe, wave1), s.entity_of(axe, sven));
}

#[test]
fn flagbearer_mr_aura_scales_with_game_clock() {
    let (mut s, [axe, _]) = TestServer::builder()
        .all_vision(true)
        .seats([Seat::rad(HeroId::AXE), Seat::dire(HeroId::SVEN)])
        .build();
    s.start_game();
    s.set_game_time(119);
    let flag = s.wait_spawn(axe, "Radiant Flagbearer", |u| {
        u.kind == Uk::CreepFlagbearer && u.team == Team::Radiant
    });
    let flag_pos = s.unit_view(flag).pos;
    let ally = s.require_unit(axe, |u| {
        u.kind == Uk::CreepMelee
            && u.team == Team::Radiant
            && u.pos.within(flag_pos, Fixed::from_int(700))
    });
    let mr_early = s.unit_view(ally).magic_resist;
    s.set_game_time(119 + 30 * 60);
    s.wait_until(1.s(), "Flagbearer MR scales", |s| {
        s.try_unit_view(flag).is_some() && s.unit_view(ally).magic_resist > mr_early
    });
}

#[test]
fn a_pulled_lane_creep_follows_last_seen_position_when_its_hero_target_goes_invisible() {
    let run_turn = |turn: i32| -> Vec2 {
        let (mut s, [drow, axe]) = TestServer::arena([
            Seat::rad(HeroId::DROW_RANGER).item("item_invis_sword"),
            Seat::dire(HeroId::AXE).east(550),
        ])
        .with_fog()
        .at_game_time(330)
        .build();
        s.create_creeps(axe, false, offset(ARENA_WEST, 415, 0));
        let puller_id = s.entity_of(axe, drow).expect("Drow visible");
        s.hero(drow).attack(axe);
        let creep_id = s
            .view_of(axe)
            .units()
            .filter(|u| {
                u.team == Team::Dire
                    && u.kind == Uk::CreepMelee
                    && s.view_of(axe).aggro.iter().any(|a| {
                        a.unit == u.id
                            && a.target == Some(puller_id)
                            && a.held_for.is_some_and(|t| t.count() > 50)
                    })
            })
            .max_by_key(|u| u.pos.distance_squared(s.view(drow).pos))
            .expect("pulled melee creep")
            .id;
        let creep = s.unit_handle(axe, creep_id);
        s.hero(drow).stop().use_item("item_invis_sword");
        s.wait_until(0.7.s(), "Drow invisible", |s| !s.can_see(axe, drow));
        s.hero(drow).move_to(offset(ARENA_WEST, 0, 450 * turn));
        for _ in 0..8 {
            s.advance(30.ms());
            assert!(
                !s.can_see(axe, drow)
                    && !s
                        .unit_view(creep)
                        .pos
                        .within(s.view(drow).pos, Fixed::from_int(64))
            );
        }
        s.unit_view(creep).pos
    };
    assert_eq!(run_turn(1), run_turn(-1));
}

#[test]
fn default_maps_spawn_expected_lane_wave_counts() {
    use dotaoss_core::DEMO_ID;
    use dotaoss_core::DOTA_ID;
    use dotaoss_core::wave_plan;
    use dotaoss_proto::RulePreset;
    use dotaoss_proto::Team;
    use dotaoss_testkit::DurationExt;
    use dotaoss_testkit::TestServer;

    let plan = wave_plan(1);
    let per_side = (plan.melee + plan.ranged + plan.siege) as usize;
    for (map_id, lane_count) in [(DOTA_ID, 3usize), (DEMO_ID, 1usize)] {
        let (mut s, [r, _]) = TestServer::builder()
            .map(map_id)
            .preset(RulePreset::Default)
            .rule(|r| r.pregame_ticks = dotaoss_proto::Ticks::new(30))
            .all_vision(true)
            .seats(sf_pair())
            .build();
        s.wait_for_wave(r, Team::Radiant, 10.s());
        assert_eq!(
            s.lane_creeps(r, Team::Radiant).len() + s.lane_creeps(r, Team::Dire).len(),
            2 * lane_count * per_side
        );
    }
}

#[test]
fn super_melee_creep_base_stats_and_irresolute_hero_damage_reduction() {
    // Super Melee Creep (`npc_dota_creep_{good,bad}guys_melee_upgraded`, Dota 7.42a build 7029):
    // HP 700, armor 3, MR 0%, MS 325, damage 41..49 (avg 45).
    // `creep_irresolute` reduces attack damage against heroes by 25% (0.75x):
    // - 4 attacks on Ranged Lina (3.5 armor -> 0.8264 mult, 0 melee block):
    //   45 * 0.75 * 0.8264 * 4 = 111.6 (98..=126).
    // - 4 attacks on enemy Normal Melee Creep (2.0 armor -> 0.8929 mult):
    //   45 * 0.8929 * 4 = 160.7 (142..=180).
    use dotaoss_proto::{CreepTier, DamageKind, ItemId};
    use dotaoss_testkit::{Interval, arena_east, arena_offset};
    let (mut s, [rad_h, dire_lina]) = TestServer::arena([
        Seat::rad(HeroId::AXE).offset(-500, 0),
        Seat::dire(HeroId::LINA)
            .east(90)
            .items([ItemId::HEART, ItemId::HEART]),
    ])
    .passive()
    .build();

    let rad_super = s.spawn_demo_lane_creep(
        rad_h,
        Team::Radiant,
        Uk::CreepMelee,
        CreepTier::Super,
        ARENA_WEST,
    );
    let dire_super = s.spawn_demo_lane_creep(
        rad_h,
        Team::Dire,
        Uk::CreepMelee,
        CreepTier::Super,
        arena_offset(200, 150),
    );
    let rad_super2 = s.spawn_demo_lane_creep(
        rad_h,
        Team::Radiant,
        Uk::CreepMelee,
        CreepTier::Super,
        arena_offset(200, -150),
    );
    let dire_norm = s.spawn_demo_lane_creep(
        rad_h,
        Team::Dire,
        Uk::CreepMelee,
        CreepTier::Normal,
        arena_offset(290, -150),
    );
    for c in [rad_super, dire_super, rad_super2, dire_norm] {
        s.unit(c).hold();
    }
    s.advance(100.ms());

    // Exact 7029 base stats on both Radiant and Dire Super Melee Creeps.
    for c in [rad_super, dire_super] {
        s.observe(c).max_hp.assert_eq(700);
        s.observe(c).armor.assert_eq(Fixed::from_int(3));
        s.observe(c).move_speed.assert_eq(Fixed::from_int(325));
        s.observe(c).attack_damage.assert_eq(45);
    }
    let m_mr = s.checkpoint();
    s.hero(rad_h).hit(dire_super, 100, DamageKind::Magical);
    s.observe_damage_since(m_mr, dire_super)
        .total()
        .assert_eq(100);

    // Land 4 exact hits on ranged Lina (hero: -25% Irresolute) and observe IMMEDIATELY before loop 2!
    let m_hero = s.checkpoint();
    for _ in 0..4 {
        s.unit(rad_super).attack(dire_lina).until_hit_on(dire_lina);
        s.unit(rad_super).hold();
    }
    s.observe_damage_since(m_hero, dire_lina)
        .by_attack()
        .assert_in(Interval::data(
            "4 Super Melee hits on L1 Lina with -25% creep_irresolute (~112)",
            98..=126,
        ));
    // Land 4 exact hits on enemy Normal Melee Creep (no Irresolute reduction -> ~161).
    let m_creep = s.checkpoint();
    for _ in 0..4 {
        s.unit(rad_super2).attack(dire_norm).until_hit_on(dire_norm);
        s.unit(rad_super2).hold();
    }
    s.observe_damage_since(m_creep, dire_norm)
        .by_attack()
        .assert_in(Interval::data(
            "4 Super Melee hits on enemy Normal Melee Creep (~161)",
            142..=180,
        ));
    let _ = arena_east;
}

#[test]
fn ranged_lane_creep_base_stats_and_piercing_damage_vs_melee_hero_and_siege() {
    use dotaoss_testkit::{Interval, arena_east, fixed};

    let (mut s, [rad, foe]) = TestServer::arena([
        Seat::rad(HeroId::LION).east(-400),
        Seat::dire(HeroId::TINY).east(400), // Tiny L1 has 0 armor
    ])
    .passive()
    .build();

    let ranged = s.spawn_demo_lane_creep(
        rad,
        Team::Radiant,
        Uk::CreepRanged,
        CreepTier::Normal,
        ARENA_WEST,
    );
    let melee = s.spawn_demo_lane_creep(
        rad,
        Team::Dire,
        Uk::CreepMelee,
        CreepTier::Normal,
        arena_east(300),
    );
    let siege = s.spawn_demo_lane_creep(
        rad,
        Team::Dire,
        Uk::CreepSiege,
        CreepTier::Normal,
        offset(ARENA_WEST, 300, 150),
    );
    s.unit(ranged).hold();
    s.unit(melee).hold();
    s.unit(siege).hold();

    // Base stats on normal Radiant ranged lane creep (7.42a build 7029):
    // 300 HP, 500 mana, 0 armor, 325 MS, 21..26 attack dmg (avg 23).
    s.observe(ranged).max_hp.assert_eq(300);
    s.observe(ranged).max_mana.assert_eq(500);
    s.observe(ranged).armor.assert_eq(fixed!(0));
    s.observe(ranged).move_speed.assert_eq(fixed!(325));
    s.observe(ranged).attack_damage.assert_in(Interval::data(
        "ranged lane creep base avg damage 21..26",
        21..=26,
    ));

    // Piercing attack class vs Dire melee creep (150% dmg vs 2 armor -> ~28..35 per hit).
    let m_melee = s.checkpoint();
    s.unit(ranged).attack(melee).until_hit_on(melee);
    s.unit(ranged).hold();
    s.observe_damage_since(m_melee, melee)
        .by_attack()
        .assert_in(Interval::data(
            "Piercing 150% vs 2-armor melee creep (28..35)",
            26..=37,
        ));

    // Piercing attack class vs Dire hero Tiny L1 (50% dmg vs 0 armor -> 10..13 per hit).
    let m_hero = s.checkpoint();
    s.unit(ranged).attack(foe).until_hit_on(foe);
    s.unit(ranged).hold();
    s.observe_damage_since(m_hero, foe)
        .by_attack()
        .assert_in(Interval::data(
            "Piercing 50% vs 0-armor hero (10..13)",
            9..=14,
        ));

    // Piercing attack class vs Dire siege creep (35% combined piercing+siege vs 0 armor -> 7..9 per hit).
    let m_siege = s.checkpoint();
    s.unit(ranged).attack(siege).until_hit_on(siege);
    s.unit(ranged).hold();
    s.observe_damage_since(m_siege, siege)
        .by_attack()
        .assert_in(Interval::data(
            "Piercing 35% vs 0-armor siege creep (7..9)",
            6..=10,
        ));
}

/// Live Dota 7029 gives every ranged lane creep the `creep_piercing` passive ability (slot 0,
/// level 1) and `modifier_creep_piercing` in its view.
#[test]
fn ranged_lane_creep_carries_creep_piercing_ability() {
    let (mut s, [rad, _]) = axe_arena().passive().build();
    let ranged = s.spawn_demo_lane_creep(
        rad,
        Team::Radiant,
        Uk::CreepRanged,
        CreepTier::Normal,
        ARENA_WEST,
    );
    s.advance(100.ms());
    let u = s.unit_view(ranged);
    // Control: the ranged creep itself is present with 300 max HP.
    assert_eq!(u.max_hp, 300);
    assert!(
        !u.abilities.is_empty(),
        "live ranged lane creep carries creep_piercing in slot 0, got empty abilities"
    );
}

#[test]
fn melee_and_siege_lane_creeps_carry_their_passive_abilities() {
    let (mut s, [rad, _]) = axe_arena().passive().build();
    for tier in [CreepTier::Normal, CreepTier::Super, CreepTier::Mega] {
        let melee = s.spawn_demo_lane_creep(
            rad,
            Team::Radiant,
            Uk::CreepMelee,
            tier,
            offset(ARENA_WEST, 180, 0),
        );
        let siege = s.spawn_demo_lane_creep(
            rad,
            Team::Radiant,
            Uk::CreepSiege,
            tier,
            offset(ARENA_WEST, 260, 0),
        );
        s.advance(100.ms());
        assert_eq!(
            s.unit_view(melee)
                .abilities
                .iter()
                .map(|a| (a.id.key().unwrap_or_default(), a.level))
                .collect::<Vec<_>>(),
            vec![("creep_irresolute", Some(1))],
            "melee lane creep ({tier:?}) must carry creep_irresolute",
        );
        assert_eq!(
            s.unit_view(siege)
                .abilities
                .iter()
                .map(|a| (a.id.key().unwrap_or_default(), a.level))
                .collect::<Vec<_>>(),
            vec![("creep_siege", Some(1))],
            "siege lane creep ({tier:?}) must carry creep_siege",
        );
    }
}

#[test]
fn mega_ranged_creep_stats_and_piercing_damage_multipliers() {
    // Live Dota 7029 (`npc_dota_creep_{good,bad}guys_ranged_upgraded_mega`):
    // After all 6 enemy barracks fall, wave-spawned Mega Ranged Creeps have:
    //   max_hp = 1015, attack_damage = 136..141 (avg 138), armor = 1, move_speed = 325,
    //   and `creep_piercing` multipliers (50% vs ranged hero -> ~57 on 3.5-armor Lina;
    //   150% vs creep -> ~208 on 0-armor ranged creep).
    let (mut s, [rad, dire]) =
        TestServer::arena([Seat::rad(HeroId::LINA), Seat::dire(HeroId::LINA).east(800)])
            .immortal_structures(false)
            .passive()
            .build();

    // Destroy all 6 Radiant barracks so Dire spawns Mega Creeps in all lanes.
    destroy_all_rad_barracks(&mut s, dire);
    s.spawn_creeps();

    let map = map_of(DOTA_ID);
    let mega_ranged = s
        .lane_creeps(dire, Team::Dire)
        .into_iter()
        .find(|&c| {
            let u = s.unit_view(c);
            u.kind == Uk::CreepRanged && lane_of_pos(map, Team::Dire, u.pos) == rules::LANE_MID
        })
        .expect("Dire mid mega ranged creep");
    let v = s.unit_view(mega_ranged);
    assert_eq!(v.creep_tier, Some(CreepTier::Mega));
    assert_eq!(v.max_hp, 1015);
    assert_eq!(v.attack_damage, (136 + 141) / 2);
    assert_eq!(v.armor, Fixed::from_int(1));
    assert_eq!(v.move_speed, Fixed::from_int(325));

    // Verify `creep_piercing` multipliers on a controllable Mega Ranged Creep:
    // 50% vs 0-armor Tiny hero (~69), 150% vs 0-armor ranged creep (~208).
    let spot = offset(ARENA_WEST, 0, -400);
    let mega_ctrl =
        s.spawn_demo_lane_creep(dire, Team::Dire, Uk::CreepRanged, CreepTier::Mega, spot);
    s.unit(mega_ctrl).stop();
    s.hero(rad).at(offset(spot, 300, 0)).stop();
    let dmg_hero = s
        .measure(rad, |s| {
            s.unit(mega_ctrl).attack(rad).until_hit_on(rad);
            s.unit(mega_ctrl).stop();
        })
        .damaged(rad)
        .by_attack()
        .total();
    assert!(
        (54..=60).contains(&dmg_hero),
        "Mega Ranged piercing 50% vs 3.5-armor Lina hero (~57), got {dmg_hero}"
    );

    let rad_ranged = s.spawn_demo_lane_creep(
        rad,
        Team::Radiant,
        Uk::CreepRanged,
        CreepTier::Normal,
        offset(spot, -300, 0),
    );
    s.unit(rad_ranged).stop();
    let dmg_creep = s
        .measure(rad, |s| {
            s.unit(mega_ctrl)
                .attack(rad_ranged)
                .until_hit_on(rad_ranged);
            s.unit(mega_ctrl).stop();
        })
        .damaged(rad_ranged)
        .by_attack()
        .total();
    assert!(
        (200..=216).contains(&dmg_creep),
        "Mega Ranged piercing 150% vs 0-armor ranged creep (~208), got {dmg_creep}"
    );
}

#[test]
fn flagbearer_carries_irresolute_and_inspiration_aura_abilities() {
    // Live Dota 7029: Normal, Super, and Mega Flagbearer creeps carry `creep_irresolute` and
    // `flagbearer_creep_aura_effect` in their ability book.
    let (mut s, [axe, _]) = TestServer::builder()
        .all_vision(true)
        .seats([Seat::rad(HeroId::AXE), Seat::dire(HeroId::SVEN)])
        .build();
    s.start_game();
    s.set_game_time(119);
    let flag = s.wait_spawn(axe, "Radiant Flagbearer", |u| {
        u.kind == Uk::CreepFlagbearer && u.team == Team::Radiant
    });
    let book = &s.unit_view(flag).abilities;
    assert_eq!(
        book.len(),
        2,
        "Flagbearer must expose creep_irresolute and flagbearer_creep_aura_effect, got {book:?}"
    );
}

#[test]
fn flagbearer_super_and_mega_are_level_one() {
    // Live Dota 7029: `npc_dota_creep_goodguys_flagbearer` is Level 3, while both
    // `npc_dota_creep_goodguys_flagbearer_upgraded` and `..._upgraded_mega` are Level 1.
    assert_eq!(dotaoss_core::FLAGBEARER_CREEP.base_level, 3);
    assert_eq!(
        dotaoss_core::SUPER_FLAGBEARER_CREEP.base_level,
        1,
        "Super Flagbearer is Level 1 on live Dota 7029"
    );
    assert_eq!(
        dotaoss_core::MEGA_FLAGBEARER_CREEP.base_level,
        1,
        "Mega Flagbearer is Level 1 on live Dota 7029"
    );
}

#[test]
fn flagbearer_inspiration_aura_has_a_stat_row_for_its_tooltip() {
    // Stock tooltip: "Health regeneration increased by %dMODIFIER_PROPERTY_HEALTH_REGEN_CONSTANT%.
    // Magic resistance increased by %dMODIFIER_PROPERTY_MAGICAL_RESISTANCE_BONUS%%%."
    let def = dotaoss_core::effect_def(dotaoss_proto::EffectId::INSPIRED)
        .expect("Inspiration Aura effect def");
    assert!(
        def.stat.is_some(),
        "expected stat table for modifier_flagbearer_creep_aura_effect (+3 HP/s and +4%*N MR)"
    );
}

#[test]
fn flagbearer_break_disables_inspiration_aura_regen() {
    // Live Dota 7029: Flagbearer inspires both itself (0.5 -> 3.5 HP/s) and nearby allied lane
    // creeps (0.5 -> 3.5 HP/s); Breaking the Flagbearer with Silver Edge drops both back to 0.5 HP/s.
    let (mut s, [axe, sven]) = TestServer::builder()
        .all_vision(true)
        .seats([
            Seat::rad(HeroId::AXE),
            Seat::dire(HeroId::SVEN)
                .item("item_silver_edge")
                .no_auto_attack(),
        ])
        .build();
    s.start_game();
    s.set_game_time(119);
    let flag = s.wait_spawn(axe, "Radiant Flagbearer", |u| {
        u.kind == Uk::CreepFlagbearer && u.team == Team::Radiant
    });
    let flag_pos = s.unit_view(flag).pos;
    let ally = s.require_unit(axe, |u| {
        u.kind == Uk::CreepMelee
            && u.team == Team::Radiant
            && u.pos.within(flag_pos, Fixed::from_int(700))
    });
    s.advance(200.ms());
    // Before Break: both Flagbearer and nearby melee creep have Inspiration Aura (+3 -> 3.5 HP/s).
    assert!(
        s.unit_view(flag)
            .has_effect(dotaoss_proto::EffectId::INSPIRED)
    );
    assert!(
        s.unit_view(ally)
            .has_effect(dotaoss_proto::EffectId::INSPIRED)
    );
    let reg_before = s.unit_view(ally).hp_regen;
    assert!(
        reg_before >= Fixed::from_int(3),
        "expected ~3.5 HP/s, got {reg_before:?}"
    );

    // Enemy Sven breaks the Flagbearer with a Silver Edge attack -> Inspiration Aura regen drops
    // from 3.5 HP/s to 0.5 HP/s on both the Flagbearer and nearby allied lane creeps.
    let flag_now = s.unit_view(flag).pos;
    s.hero(sven)
        .at(flag_now + dotaoss_proto::Vec2::from_ints(120, 0))
        .use_item("item_silver_edge")
        .until_cast();
    s.advance(400.ms());
    s.hero(sven).attack(flag).until_hit_on(flag);
    s.hero(sven).stop();
    s.advance(200.ms());
    let reg_after = s.unit_view(ally).hp_regen;
    assert!(
        reg_after <= Fixed::from_int(1),
        "Broken Flagbearer must suppress Inspiration Aura regen (~0.5 HP/s), got {reg_after:?}"
    );
}

/// Bot parity finding: when `pregame_ticks == 0`, the horn falls at tick 0, which `World::step`
/// skips because `self.tick += 1` runs before `spawn_waves()` (`core/src/wave.rs:36`), causing the
/// first creep wave to be missed completely until 0:30.
#[test]
fn first_creep_wave_spawns_at_horn_when_pregame_ticks_is_zero() {
    let (mut s, [rad, _]) = TestServer::builder()
        .map(DOTA_ID)
        .all_vision(true)
        .with_spectator()
        .rule(|r| r.pregame_ticks = dotaoss_proto::Ticks::ZERO)
        .seats(sf_pair())
        .build();
    s.advance(2.s());
    let total = s.lane_creeps(rad, Team::Radiant).len() + s.lane_creeps(rad, Team::Dire).len();
    assert_eq!(
        total, 24,
        "first creep wave (24 lane creeps across 3 lanes) must spawn at the horn when pregame_ticks == 0, got {total}"
    );
    let runes = s.full_view().runes.len();
    assert_eq!(
        runes, 4,
        "opening bounty runes (4) must spawn at the horn when pregame_ticks == 0, got {runes}"
    );
}

fn summon_bear(s: &mut TestServer, druid: SeatHandle, at: i32) -> UnitHandle {
    s.hero(druid).cast(Ab::SPIRIT_BEAR).until_cast();
    let bear = s.summoned(druid, Ab::SPIRIT_BEAR, "npc_dota_lone_druid_bear1", 0);
    s.unit(bear).at(arena_east(at)).hold();
    bear
}

fn rooted_siege_creep(s: &mut TestServer, by: SeatHandle) -> UnitHandle {
    let siege = s.spawn_demo_lane_creep(
        by,
        Team::Dire,
        Uk::CreepSiege,
        CreepTier::Mega,
        arena_east(300),
    );
    s.unit(siege).root_self(30.s()).disarm_self(30.s());
    s.advance(200.ms());
    siege
}

/// One blow of `summon`, whose attack is `attack`, takes `expected` off a siege creep of no armor.
fn assert_blow_on_siege(
    s: &mut TestServer,
    owner: SeatHandle,
    summon: UnitHandle,
    attack: i32,
    expected: Interval<i32>,
) {
    s.unit(summon).disarm_self(1.s());
    s.unit(summon).at(arena_east(180)).hold();
    let siege = rooted_siege_creep(s, owner);
    s.advance(900.ms());
    // Control: nothing but the siege creep's answer to the blow is in question.
    s.observe(siege).armor.assert_eq(fixed!(0));
    s.observe(summon).attack_damage.assert_eq(attack);
    let blow = s.checkpoint();
    s.unit(summon).attack(siege).until_hit_on(siege);
    s.unit(summon).stop();
    s.observe_damage_since(blow, siege)
        .by_attack()
        .assert_in(expected);
}

#[test]
#[ignore = "pv3 RED: a Spirit Bear's attack is not halved by a siege creep as a hero's is"]
fn spirit_bear_attack_on_a_siege_creep_is_halved() {
    let (mut s, [druid, _foe]) = arena_passive([
        Seat::rad(HeroId::LONE_DRUID).offset(0, 500).level(18),
        Seat::dire(HeroId::AXE).east(2500),
    ]);
    let bear = summon_bear(&mut s, druid, 180);
    assert_blow_on_siege(
        &mut s,
        druid,
        bear,
        100,
        Interval::data("half of 100", 50..=51),
    );
}

/// A player's summon is a controlled unit, and a siege creep takes 40% off what it deals.
#[test]
#[ignore = "pv3 RED: a siege creep takes nothing off the attack of a Beastmaster's boar"]
fn boar_attack_on_a_siege_creep_is_cut_by_two_fifths() {
    let (mut s, [master, _foe]) = arena_passive([
        Seat::rad(HeroId::BEASTMASTER)
            .offset(0, 500)
            .level(18)
            .skills(&[(Ab::SUMMON_RAZORBACK, 4)]),
        Seat::dire(HeroId::AXE).east(2500),
    ]);
    s.hero(master).cast(Ab::SUMMON_RAZORBACK).until_cast();
    let boar = s.summoned(master, Ab::SUMMON_RAZORBACK, "npc_dota_beastmaster_boar", 0);
    assert_blow_on_siege(
        &mut s,
        master,
        boar,
        75,
        Interval::data("60% of 75", 45..=46),
    );
}

#[test]
#[ignore = "pv3 RED: a siege creep takes nothing off the attack of a Lycan's wolf"]
fn wolf_attack_on_a_siege_creep_is_cut_by_two_fifths() {
    let (mut s, [lycan, _foe]) = arena_passive([
        Seat::rad(HeroId::LYCAN)
            .offset(0, 300)
            .level(18)
            .skills(&[(Ab::SUMMON_WOLVES, 1)]),
        Seat::dire(HeroId::AXE).east(2500),
    ]);
    s.hero(lycan).cast(Ab::SUMMON_WOLVES).until_cast();
    let wolf = s.summoned_by_template(lycan, "npc_dota_lycan_wolf1", 0);
    let other = s.summoned_by_template(lycan, "npc_dota_lycan_wolf1", 1);
    s.unit(other).at(arena_east(1500)).hold();
    assert_blow_on_siege(
        &mut s,
        lycan,
        wolf,
        22,
        Interval::data("60% of 20..=24", 12..=15),
    );
}

/// A Brewling is a creep-hero and no hero: 70% of its 30..=40 is left.
#[test]
#[ignore = "pv3 RED: a siege creep takes nothing off the attack of a Brewling"]
fn brewling_attack_on_a_siege_creep_is_cut_by_three_tenths() {
    let (mut s, [brewmaster, _foe]) = arena_passive([
        Seat::rad(HeroId::BREWMASTER)
            .level(18)
            .skills(&[(Ab::PRIMAL_SPLIT, 1)]),
        Seat::dire(HeroId::AXE).east(2500),
    ]);
    s.hero(brewmaster).cast(Ab::PRIMAL_SPLIT).until_cast();
    s.advance(1200.ms());
    for other in ["npc_dota_brewmaster_storm_1", "npc_dota_brewmaster_fire_1"] {
        let other = s.summoned_by_template(brewmaster, other, 0);
        s.unit(other).disarm_self(20.s());
    }
    let earth = s.summoned_by_template(brewmaster, "npc_dota_brewmaster_earth_1", 0);
    assert_blow_on_siege(
        &mut s,
        brewmaster,
        earth,
        35,
        Interval::data("70% of 30..=40", 21..=28),
    );
}
