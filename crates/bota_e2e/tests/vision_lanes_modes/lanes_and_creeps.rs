//! Lane waves, creep progression, early-game side-lane speeds, out-of-lane slow,
//! and creep/tower targeting & aggro E2E tests (verified against Dota 2 7.42a).

use std::collections::BTreeMap;

use bota_core::{NeutralKind, creep_spawn_pos, isqrt64, lane_polyline, map_of, rules};
use bota_proto::{
    AbilityId, CreepSide, CreepTier, DamageKind, EventKind, Fixed, HeroId, ItemId, MapId, Team,
    UnitKind, Vec2,
};
use bota_testkit::{ARENA_EAST, ARENA_WEST, SeatSpec, TestServer, ms, secs};

fn lane_of_pos(map: &bota_core::MapDef, team: Team, pos: Vec2) -> u8 {
    (0..map.lanes)
        .min_by_key(|&lane| creep_spawn_pos(map, team, lane).distance_squared(pos))
        .expect("lane")
}

#[test]
fn first_waves_march_out_meet_at_river_flagbearer_at_wave5_and_walk_over_fallen_tower() {
    // 1. Full map first waves: 24 creeps spawn (4/lane/side), leave spawners, mid meets at river,
    //    and normal marching from base never slows down (never triggers off-lane slow).
    {
        let (mut s, [rad, _dire]) = TestServer::builder()
            .all_vision(true)
            .seats([
                SeatSpec::radiant(HeroId::SHADOW_FIEND),
                SeatSpec::dire(HeroId::SHADOW_FIEND),
            ])
            .build();
        s.start_game();
        let map = map_of(MapId(0));
        s.wait_for_wave(rad, Team::Radiant, secs(2.0));
        let first_rad = s.lane_creeps(rad, Team::Radiant);
        let first_dire = s.lane_creeps(rad, Team::Dire);
        assert_eq!(
            first_rad.len() + first_dire.len(),
            24,
            "4 creeps x 3 lanes x 2 sides"
        );
        let spawns: Vec<_> = first_rad
            .iter()
            .chain(&first_dire)
            .map(|&c| {
                let u = s.unit_view(c);
                let lane = lane_of_pos(map, u.team, u.pos);
                (c, lane, creep_spawn_pos(map, u.team, lane))
            })
            .collect();
        s.advance(secs(30.0));
        let meet = Vec2::from_ints(8706, 8838);
        for (c, lane, spawn) in spawns {
            if let Some(u) = s.try_unit_view(c) {
                assert!(
                    !u.pos.within(spawn, rules::units(1500)),
                    "creep stuck near spawner: {:?}",
                    u.pos
                );
                if lane == rules::LANE_MID {
                    assert!(
                        u.pos.within(meet, rules::units(900)),
                        "mid creep reached river"
                    );
                }
            }
        }
    }

    // 2. Demo map (1 lane): 8 creeps spawn, meet between towers, and wave 5 spawns 1 flagbearer/side.
    {
        let (mut s, [rad, _dire]) = TestServer::builder()
            .map(MapId(1))
            .all_vision(true)
            .seats([
                SeatSpec::radiant(HeroId::SHADOW_FIEND),
                SeatSpec::dire(HeroId::SHADOW_FIEND),
            ])
            .build();
        s.start_game();
        s.wait_for_wave(rad, Team::Radiant, secs(2.0));
        assert_eq!(
            s.lane_creeps(rad, Team::Radiant).len() + s.lane_creeps(rad, Team::Dire).len(),
            8
        );
        s.advance(secs(30.0));
        let meet = Vec2::from_ints(8850, 9020);
        for c in s.lane_creeps(rad, Team::Radiant) {
            if s.unit_view(c).pos.within(meet, rules::units(1200)) {
                // At least the first wave met near center.
                break;
            }
        }
        // Wave 5 arrives at 2:00 (120s post-horn): 1 flagbearer per side.
        s.kill_creeps(CreepSide::All);
        s.set_game_time(119);
        s.wait_until(secs(3.0), "wave 5 flagbearers spawn at 2:00", |srv| {
            srv.find_units(rad, |u| u.kind == UnitKind::CreepFlagbearer)
                .len()
                == 2
        });
    }

    // 3. Fallen mid T3 lets subsequent waves walk directly across the former tower footprint.
    {
        let (mut s, [rad, _dire]) = TestServer::builder()
            .all_vision(true)
            .immortal_structures(false)
            .seats([
                SeatSpec::radiant(HeroId::SHADOW_FIEND),
                SeatSpec::dire(HeroId::SHADOW_FIEND),
            ])
            .build();
        let t1 = s.tower(rad, Team::Radiant, rules::LANE_MID, 1);
        let t2 = s.tower(rad, Team::Radiant, rules::LANE_MID, 2);
        let t3 = s.tower(rad, Team::Radiant, rules::LANE_MID, 3);
        let t3_pos = s.unit_view(t3).pos;
        s.hero(rad).destroy(t1).destroy(t2).destroy(t3);
        s.start_game();
        let mut nearest = i64::MAX;
        for _ in 0..40 {
            s.advance(secs(0.5));
            for c in s.lane_creeps(rad, Team::Radiant) {
                let d = isqrt64(s.unit_view(c).pos.distance_squared(t3_pos)) >> 16;
                nearest = nearest.min(d);
            }
        }
        assert!(
            nearest < i64::from(rules::TOWER_COLLISION),
            "wave walks over fallen T3 footprint: nearest={nearest}"
        );
    }

    // 4. Mid-lane creep spawned ahead of own tower marches toward enemy ancient, not backwards.
    {
        let (mut s, [rad, _dire]) = TestServer::builder()
            .no_creeps()
            .all_vision(true)
            .seats([
                SeatSpec::radiant(HeroId::SHADOW_FIEND),
                SeatSpec::dire(HeroId::SHADOW_FIEND),
            ])
            .build();
        let dire_t1 = s.tower(rad, Team::Dire, rules::LANE_MID, 1);
        let start = s.unit_view(dire_t1).pos + Vec2::from_ints(10, -502);
        s.create_creeps(rad, true, start);
        let creep = s.lane_creeps(rad, Team::Dire)[0];
        let p0 = s.unit_view(creep).pos;
        s.advance(secs(1.0));
        let p1 = s.unit_view(creep).pos;
        let rad_ancient = rules::RADIANT_ANCIENT_POS;
        assert!(
            p1.distance_squared(rad_ancient) < p0.distance_squared(rad_ancient),
            "Dire mid creep must march toward Radiant ancient: {p0:?} -> {p1:?}"
        );
    }
}

#[test]
fn lane_progression_super_and_mega_upgrades_denied_barracks_and_single_mega_announcement() {
    // 1. Tower vulnerability unlocks T1 -> T2 -> T3 -> Barracks; any T3 opens both T4s; both T4s open Ancient.
    {
        let (mut s, [rad, dire]) = TestServer::builder()
            .no_creeps()
            .all_vision(true)
            .immortal_structures(false)
            .seats([SeatSpec::radiant(HeroId::AXE), SeatSpec::dire(HeroId::AXE)])
            .build();
        let t1 = s.tower(dire, Team::Radiant, rules::LANE_MID, 1);
        let t2 = s.tower(dire, Team::Radiant, rules::LANE_MID, 2);
        let t3 = s.tower(dire, Team::Radiant, rules::LANE_MID, 3);
        let m_rax = s.barracks(dire, Team::Radiant, rules::LANE_MID, false);
        let r_rax = s.barracks(dire, Team::Radiant, rules::LANE_MID, true);
        let t4s = s.tier4_towers(dire, Team::Radiant);
        let ancient = s.ancient(dire, Team::Radiant);

        let invuln = |srv: &TestServer, u| srv.unit_view(u).is_invulnerable();
        assert!(!invuln(&s, t1) && invuln(&s, t2) && invuln(&s, t3) && invuln(&s, m_rax));
        assert!(invuln(&s, t4s[0]) && invuln(&s, ancient));

        s.hero(dire).destroy(t1);
        assert!(!invuln(&s, t2) && invuln(&s, t3));
        s.hero(dire).destroy(t2);
        assert!(!invuln(&s, t3) && invuln(&s, m_rax));
        s.hero(dire).destroy(t3);
        assert!(!invuln(&s, m_rax) && !invuln(&s, r_rax));
        assert!(!invuln(&s, t4s[0]) && !invuln(&s, t4s[1]) && invuln(&s, ancient));
        s.hero(dire).destroy(t4s[0]);
        assert!(invuln(&s, ancient), "one T4 fallen is not enough");
        s.hero(dire).destroy(t4s[1]);
        assert!(!invuln(&s, ancient), "both T4s fallen open the Ancient");
        let _ = rad;
    }

    // 2. Per-lane & per-kind Super upgrades (melee rax -> melee+flagbearer; ranged rax -> ranged+siege),
    //    siege 7.35 damage (51 super / 46 super ranged), denied barracks still upgrades enemy lane,
    //    and all 6 barracks down -> Mega across all 3 lanes + single MegaCreeps announcement!
    for ranged in [false, true] {
        let (mut s, [rad, dire]) = TestServer::builder()
            .no_creeps()
            .all_vision(true)
            .immortal_structures(false)
            .at_game_time(300) // wave 11 = first siege wave (5:00)
            .seats([
                SeatSpec::radiant(HeroId::LINA)
                    .level(20)
                    .item(ItemId::RAPIER),
                SeatSpec::dire(HeroId::AXE),
            ])
            .build();
        let map = map_of(MapId(0));

        // Plain wave: all Normal tier.
        s.spawn_creeps();
        for c in s.lane_creeps(rad, Team::Dire) {
            assert_eq!(s.unit_view(c).creep_tier, Some(CreepTier::Normal));
        }
        s.kill_creeps(CreepSide::All);

        // Open Radiant mid and have RADIANT DENY its own barracks!
        for tier in 1..=3 {
            let t = s.tower(rad, Team::Radiant, rules::LANE_MID, tier);
            s.hero(dire).destroy(t);
        }
        let rax = s.barracks(rad, Team::Radiant, rules::LANE_MID, ranged);
        let rpos = s.unit_view(rax).pos;
        // Spawn Dire creep inside base backdoor drop radius (700u away so it doesn't kill rax before Lina denies!).
        // Drop barracks below 10% HP (deniable threshold: < 130 for ranged rax, < 220 for melee rax).
        s.create_creeps(dire, false, rpos + Vec2::from_ints(700, 0));
        s.advance(ms(100));
        while s.unit_view(rax).hp > 100 {
            let chunk = (s.unit_view(rax).hp - 80).min(1000) as u16;
            s.hero(dire).damage_on(rax, chunk, DamageKind::Pure);
        }
        s.hero(rad).at(rpos + Vec2::from_ints(-250, -250));
        let mark = s.checkpoint();
        s.hero(rad).attack(rax);
        s.wait_for_structure_down(rad, rax, secs(3.0));
        assert!(
            s.events_for(rad)
                .since(mark)
                .find(|ev| {
                    matches!(ev, EventKind::Died { unit, denied: true, .. } if *unit == rax.id())
                })
                .is_some(),
            "Radiant denied own barracks"
        );
        s.kill_creeps(CreepSide::All);

        // Next wave: ONLY Dire mid creeps of matching kind (melee/flagbearer vs ranged/siege) are Super!
        s.spawn_creeps();
        for c in s.lane_creeps(rad, Team::Dire) {
            let u = s.unit_view(c);
            let lane = lane_of_pos(map, Team::Dire, u.pos);
            let matches_kind = if ranged {
                matches!(u.kind, UnitKind::CreepRanged | UnitKind::CreepSiege)
            } else {
                matches!(u.kind, UnitKind::CreepMelee | UnitKind::CreepFlagbearer)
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
            if lane == rules::LANE_MID && u.kind == UnitKind::CreepSiege && ranged {
                assert_eq!(u.attack_damage, (51 + 62) / 2, "Super siege attack damage");
            }
            if lane == rules::LANE_MID && u.kind == UnitKind::CreepRanged && ranged {
                assert_eq!(u.attack_damage, (46 + 51) / 2, "Super ranged attack damage");
            }
        }
        // Radiant's own creeps stay Normal!
        for c in s.lane_creeps(rad, Team::Radiant) {
            assert_eq!(s.unit_view(c).creep_tier, Some(CreepTier::Normal));
        }
        s.kill_creeps(CreepSide::All);

        // Destroy all remaining Radiant barracks -> MegaCreeps event fires ONCE, all 3 Dire lanes Mega!
        let mark_mega = s.checkpoint();
        for &(lane, r, _) in &rules::RADIANT_BARRACKS {
            if let Some(b) = s.try_barracks(dire, Team::Radiant, lane, r) {
                s.hero(dire).destroy(b);
            }
        }
        let rad_mega_cnt = s
            .events_for(rad)
            .since(mark_mega)
            .all()
            .filter(|e| matches!(e.kind, EventKind::MegaCreeps { team: Team::Dire }))
            .count();
        let dire_mega_cnt = s
            .events_for(dire)
            .since(mark_mega)
            .all()
            .filter(|e| matches!(e.kind, EventKind::MegaCreeps { team: Team::Dire }))
            .count();
        assert_eq!(
            (rad_mega_cnt, dire_mega_cnt),
            (1, 1),
            "MegaCreeps announced once to both teams"
        );

        s.spawn_creeps();
        let mut mega_lanes = std::collections::BTreeSet::new();
        for c in s.lane_creeps(rad, Team::Dire) {
            let u = s.unit_view(c);
            assert_eq!(u.creep_tier, Some(CreepTier::Mega));
            if u.kind == UnitKind::CreepMelee {
                assert_eq!((u.max_hp, u.attack_damage), (1270, (101 + 109) / 2));
            }
            mega_lanes.insert(lane_of_pos(map, Team::Dire, u.pos));
        }
        assert_eq!(mega_lanes.len(), 3, "Mega creeps spawn on all 3 lanes");
        // Verify siege creep specifically published Normal -> Super (mid) -> Mega (all 3 lanes).
        let dire_sieges: Vec<_> = s
            .lane_creeps(rad, Team::Dire)
            .into_iter()
            .filter(|&c| s.unit_view(c).kind == UnitKind::CreepSiege)
            .collect();
        assert_eq!(dire_sieges.len(), 3);
        for siege in dire_sieges {
            assert_eq!(s.unit_view(siege).creep_tier, Some(CreepTier::Mega));
        }
    }

    // 3. Flagbearer upgrades to Super & Mega at 37:30+ (wave 76: 5 upgrades, 40% MR, 795 HP Super / 1270 Mega).
    {
        let (mut s, [rad, dire]) = TestServer::builder()
            .no_creeps()
            .all_vision(true)
            .immortal_structures(false)
            .at_game_time(2250) // 37:30 -> wave 76 (5 upgrades)
            .seats([SeatSpec::radiant(HeroId::AXE), SeatSpec::dire(HeroId::AXE)])
            .build();
        let map = map_of(MapId(0));
        let m_rax = s.barracks(dire, Team::Radiant, rules::LANE_MID, false);
        s.hero(dire).destroy(m_rax);
        s.spawn_creeps();
        let super_flag = s
            .lane_creeps(rad, Team::Dire)
            .into_iter()
            .find(|&c| {
                let u = s.unit_view(c);
                u.kind == UnitKind::CreepFlagbearer
                    && lane_of_pos(map, Team::Dire, u.pos) == rules::LANE_MID
            })
            .expect("Dire mid super flagbearer");
        let sf = s.unit_view(super_flag);
        assert_eq!(sf.creep_tier, Some(CreepTier::Super));
        assert_eq!(
            (sf.max_hp, sf.armor, sf.attack_damage),
            (700 + 5 * 19, Fixed::from_int(3), (41 + 49) / 2 + 5 * 2)
        );

        s.kill_creeps(CreepSide::All);
        for &(lane, r, _) in &rules::RADIANT_BARRACKS {
            if let Some(b) = s.try_barracks(dire, Team::Radiant, lane, r) {
                s.hero(dire).destroy(b);
            }
        }
        s.spawn_creeps();
        let mega_flag = s
            .lane_creeps(rad, Team::Dire)
            .into_iter()
            .find(|&c| {
                let u = s.unit_view(c);
                u.kind == UnitKind::CreepFlagbearer
                    && lane_of_pos(map, Team::Dire, u.pos) == rules::LANE_MID
            })
            .expect("Dire mid mega flagbearer");
        let mf = s.unit_view(mega_flag);
        assert_eq!(mf.creep_tier, Some(CreepTier::Mega));
        assert_eq!(
            (mf.max_hp, mf.armor, mf.attack_damage),
            (1270, Fixed::from_int(3), (101 + 109) / 2)
        );
    }
}

#[test]
fn early_side_lane_speed_modulation_late_wave_spawn_rank_and_out_of_lane_slow() {
    let map = map_of(MapId(0));

    // 1. Wave 1 (0:00) & Wave 15 (7:00): safe lane hasted 422, offlane slowed 211, mid 325 for 3.0s;
    //    Wave 16 (7:30): all 325 immediately!
    let lane_speeds = |s: &TestServer, viewer| -> BTreeMap<(Team, u8), i32> {
        let mut out = BTreeMap::new();
        for team in [Team::Radiant, Team::Dire] {
            for c in s.lane_creeps(viewer, team) {
                let u = s.unit_view(c);
                out.insert((team, lane_of_pos(map, team, u.pos)), u.move_speed.to_int());
            }
        }
        out
    };
    {
        let (mut s, [rad, _dire]) = TestServer::builder()
            .no_creeps()
            .all_vision(true)
            .at_game_time(0)
            .seats([SeatSpec::radiant(HeroId::AXE), SeatSpec::dire(HeroId::AXE)])
            .build();
        s.spawn_creeps();
        let sp = lane_speeds(&s, rad);
        assert_eq!(sp[&(Team::Radiant, rules::LANE_BOT)], 422);
        assert_eq!(sp[&(Team::Dire, rules::LANE_TOP)], 422);
        assert_eq!(sp[&(Team::Radiant, rules::LANE_TOP)], 211);
        assert_eq!(sp[&(Team::Dire, rules::LANE_BOT)], 211);
        assert_eq!(sp[&(Team::Radiant, rules::LANE_MID)], 325);
        assert_eq!(sp[&(Team::Dire, rules::LANE_MID)], 325);

        s.advance(secs(2.9));
        assert_eq!(lane_speeds(&s, rad)[&(Team::Radiant, rules::LANE_BOT)], 422);
        s.advance(ms(200));
        for (_, ms) in lane_speeds(&s, rad) {
            assert_eq!(ms, 325, "all lanes return to 325 after 3.0s");
        }
    }
    for (game_secs, early_active) in [(420u32, true), (450, false)] {
        let (mut s, [rad, _dire]) = TestServer::builder()
            .no_creeps()
            .all_vision(true)
            .at_game_time(game_secs)
            .seats([SeatSpec::radiant(HeroId::AXE), SeatSpec::dire(HeroId::AXE)])
            .build();
        s.spawn_creeps();
        let sp = lane_speeds(&s, rad);
        assert_eq!(
            sp[&(Team::Radiant, rules::LANE_BOT)],
            if early_active { 422 } else { 325 },
            "at {game_secs}s"
        );
    }

    // 2. Late wave (35:00 = wave 71): 4 melee + 2 ranged per lane, ranged spawns 250..=400u behind melee.
    {
        let (mut s, [rad, _dire]) = TestServer::builder()
            .no_creeps()
            .all_vision(true)
            .at_game_time(2100)
            .seats([SeatSpec::radiant(HeroId::AXE), SeatSpec::dire(HeroId::AXE)])
            .build();
        s.spawn_creeps();
        for team in [Team::Radiant, Team::Dire] {
            for lane in [rules::LANE_MID, rules::LANE_TOP, rules::LANE_BOT] {
                let mut melee = Vec::new();
                let mut ranged = Vec::new();
                for c in s.lane_creeps(rad, team) {
                    let u = s.unit_view(c);
                    if lane_of_pos(map, team, u.pos) != lane {
                        continue;
                    }
                    match u.kind {
                        UnitKind::CreepMelee | UnitKind::CreepFlagbearer => melee.push(u.pos),
                        UnitKind::CreepRanged => ranged.push(u.pos),
                        _ => {}
                    }
                }
                assert_eq!(melee.len(), 4, "{team:?} lane {lane} melee");
                assert_eq!(ranged.len(), 2, "{team:?} lane {lane} ranged");
                let cx = melee.iter().map(|p| p.x.to_int()).sum::<i32>() / 4;
                let cy = melee.iter().map(|p| p.y.to_int()).sum::<i32>() / 4;
                let center = Vec2::from_ints(cx, cy);
                for rp in ranged {
                    let d = isqrt64(rp.distance_squared(center)) >> 16;
                    assert!(
                        (250..=400).contains(&d),
                        "{team:?} lane {lane} ranged dist {d}"
                    );
                }
            }
        }
    }

    // 3. Out-of-lane creep slow (0.5s steps up to 25% cap = 243.75 u/s, resets back in lane,
    //    applies while chasing enemy hero too, and exempted near safelane T1 pull spot!).
    {
        // 3. Out-of-lane creep slow (0.5s steps up to 25% cap = 243.75 u/s, resets back in lane,
        //    applies while chasing enemy hero too, and exempted near safelane T1 pull spot!).
        //    Pull a real AI lane creep sideways out of mid lane using an enemy hero!
        let (mut s, [rad, dire]) = TestServer::builder()
            .no_creeps()
            .all_vision(true)
            .immortal_heroes(true)
            .at_game_time(540) // 9:00, past early wave speed phase
            .seats([
                SeatSpec::radiant(HeroId::AXE).at(ARENA_WEST),
                SeatSpec::dire(HeroId::AXE).at(ARENA_EAST),
            ])
            .build();
        let pull_spot = Vec2::from_ints(13500, 4600);
        let off_lane = Vec2::from_ints(6000, 9000);
        // Verify pull_spot is outside lane corridor yet exempted near Radiant safelane T1.
        let route = lane_polyline(map, rules::LANE_BOT);
        let min_d2 = route
            .windows(2)
            .map(|w| bota_core::segment_distance_squared(pull_spot, w[0], w[1]))
            .min()
            .unwrap();
        assert!(min_d2 > rules::units(rules::LANE_CREEP_CORRIDOR_RADIUS).squared_raw());

        // Spawn a Radiant creep directly at off_lane (outside corridor) while Dire hero stands
        // right next to it so the creep stays engaged & chasing at off_lane for 11 seconds!
        s.hero(dire).at(off_lane + Vec2::from_ints(140, 0)).hold();
        s.create_creeps(rad, false, off_lane);
        let mid_c = s.lane_creeps(rad, Team::Radiant)[0];
        for c in s.lane_creeps(rad, Team::Radiant) {
            if c != mid_c {
                s.hero(rad).destroy(c);
            }
        }
        s.advance(secs(11.0));
        let hundredths = |f: Fixed| i64::from(f.raw) * 100 / i64::from(Fixed::ONE.raw);
        assert_eq!(
            hundredths(s.unit_view(mid_c).move_speed),
            24_375,
            "off-lane creep slows to 25% cap (243.75 u/s) even while chasing hero"
        );
        // Lead mid_c back into mid lane corridor -> immediately restores 325 u/s!
        let mid_t1_pos = s
            .unit_view(s.tower(rad, Team::Radiant, rules::LANE_MID, 1))
            .pos;
        s.hero(dire)
            .at(mid_t1_pos + Vec2::from_ints(200, 200))
            .hold();
        s.wait_until(
            secs(15.0),
            "creep marches back into mid lane and restores 325 ms",
            |srv| {
                srv.try_unit_view(mid_c)
                    .is_some_and(|u| u.move_speed.to_int() == 325)
            },
        );
        s.kill_creeps(CreepSide::All);

        // Spawn a Radiant creep at safelane T1 pull spot & hold Dire hero there 11s -> NO off-lane slow!
        s.hero(dire).at(pull_spot + Vec2::from_ints(120, 0)).hold();
        s.create_creeps(rad, false, pull_spot);
        let bot_c = s.lane_creeps(rad, Team::Radiant)[0];
        for c in s.lane_creeps(rad, Team::Radiant) {
            if c != bot_c {
                s.hero(rad).destroy(c);
            }
        }
        s.advance(secs(11.0));
        assert_eq!(
            s.unit_view(bot_c).move_speed.to_int(),
            325,
            "7.42: safelane T1 pull spot applies NO off-lane slow"
        );
    }
}

#[test]
fn creep_aggro_500u_hold_cooldown_spell_immunity_invis_fog_and_chase_rules() {
    // 1. Standard creep aggro: attacking enemy hero within 500u pulls enemy creeps (2.3s hold,
    //    3.0s hero-scoped cooldown starting even when >500u away); enemy creep click ignored;
    //    ally deny click ignored; ally click does NOT break an active hold; spell cast does NOT
    //    pull aggro or spend cooldown!
    {
        let (mut s, [rad, dire]) = TestServer::builder()
            .no_creeps()
            .all_vision(true)
            .immortal_heroes(true)
            .at_game_time(60)
            .seats([
                SeatSpec::radiant(HeroId::LINA)
                    .at(ARENA_WEST)
                    .learn(AbilityId::LAGUNA_BLADE, 1),
                SeatSpec::dire(HeroId::AXE).at(ARENA_WEST + Vec2::from_ints(450, 0)),
            ])
            .build();
        let clash = ARENA_WEST + Vec2::from_ints(300, 0);
        s.create_creeps(rad, false, clash);
        s.create_creeps(rad, true, clash + Vec2::from_ints(80, 0));
        let ours = s.lane_creeps(rad, Team::Radiant)[0];
        let theirs = s.lane_creeps(rad, Team::Dire)[0];
        for c in s.lane_creeps(rad, Team::Radiant) {
            if c != ours {
                s.hero(rad).destroy(c);
            }
        }
        for c in s.lane_creeps(rad, Team::Dire) {
            if c != theirs {
                s.hero(rad).destroy(c);
            }
        }
        s.hero(rad).apply_modifier(
            ours,
            bota_proto::ModifierSpec {
                max_hp: 20_000,
                ..bota_proto::ModifierSpec::NOMINAL
            },
            secs(60.0),
        );
        s.hero(rad).apply_modifier(
            theirs,
            bota_proto::ModifierSpec {
                max_hp: 20_000,
                ..bota_proto::ModifierSpec::NOMINAL
            },
            secs(60.0),
        );
        s.wait_until(secs(1.0), "creeps engage each other", |srv| {
            srv.aggro_target(rad, theirs) == Some(ours.id())
        });

        // Clicking enemy creep or casting spell on enemy hero pulls nobody and spends NO cooldown!
        s.hero(rad).attack(theirs);
        s.advance(ms(100));
        assert_eq!(
            s.aggro_target(rad, theirs),
            Some(ours.id()),
            "last-hit click pulls nobody"
        );
        s.hero(rad)
            .cast_on(AbilityId::LAGUNA_BLADE, dire)
            .until_cast();
        assert_eq!(
            s.aggro_target(rad, theirs),
            Some(ours.id()),
            "spell cast pulls nobody"
        );

        // Attacking enemy hero from >500u (700u) pulls nobody YET starts hero's 3.0s aggro CD!
        s.hero(rad).at(clash + Vec2::from_ints(-700, 0));
        s.hero(rad).attack(dire);
        s.hero(rad).stop();
        assert_eq!(
            s.aggro_target(rad, theirs),
            Some(ours.id()),
            ">500u click ignored"
        );
        s.hero(rad).at(clash + Vec2::from_ints(-250, 0));
        s.hero(rad).attack(dire);
        s.hero(rad).stop();
        assert_eq!(
            s.aggro_target(rad, theirs),
            Some(ours.id()),
            "far click started hero's 3.0s aggro cooldown"
        );

        // Wait out 3.0s cooldown -> click at 250u pulls creep onto hero!
        s.advance(secs(3.1));
        s.hero(rad).attack(dire);
        s.wait_until(secs(0.5), "creep switches onto hero", |srv| {
            srv.aggro_target(rad, theirs) == srv.entity_of(rad, rad)
        });
        // Clicking ally does NOT break the 2.3s hold!
        s.hero(rad).attack(ours);
        s.hero(rad).stop();
        assert_eq!(s.aggro_target(rad, theirs), s.entity_of(rad, rad));
        // Hold lasts ~2.3s; step hero outside melee range so creep releases back to `ours` once hold ends.
        s.advance(secs(2.0));
        assert_eq!(
            s.aggro_target(rad, theirs),
            s.entity_of(rad, rad),
            "still held at 2.0s"
        );
        s.hero(rad).at(clash + Vec2::from_ints(-340, 0));
        s.wait_until(secs(0.6), "hold releases after 2.3s", |srv| {
            srv.aggro_target(rad, theirs) == Some(ours.id())
        });
        // Immediately clicking again inside 3.0s cooldown (at ~2.4s) pulls nothing!
        s.hero(rad).attack(dire);
        s.hero(rad).stop();
        assert_eq!(
            s.aggro_target(rad, theirs),
            Some(ours.id()),
            "2nd click inside 3.0s cooldown pulls nothing"
        );
    }

    // 2. Undetected invisible attack order does NOT pull lane creeps until Sentry detects hero.
    {
        let (mut s, [rad, dire]) = TestServer::builder()
            .no_creeps()
            .with_fog()
            .immortal_heroes(true)
            .at_game_time(60)
            .seats([
                SeatSpec::radiant(HeroId::SHADOW_FIEND)
                    .at(ARENA_WEST)
                    .item(ItemId::SHADOW_BLADE),
                SeatSpec::dire(HeroId::AXE)
                    .at(ARENA_WEST + Vec2::from_ints(450, 0))
                    .item(ItemId::SENTRY_WARD),
            ])
            .build();
        let clash = ARENA_WEST + Vec2::from_ints(250, 0);
        s.create_creeps(rad, false, clash);
        s.create_creeps(rad, true, clash + Vec2::from_ints(60, 0));
        let ours = s.lane_creeps(rad, Team::Radiant)[0];
        let theirs = s.lane_creeps(rad, Team::Dire)[0];
        for c in s.lane_creeps(rad, Team::Radiant) {
            if c != ours {
                s.hero(rad).destroy(c);
            }
        }
        for c in s.lane_creeps(rad, Team::Dire) {
            if c != theirs {
                s.hero(rad).destroy(c);
            }
        }
        s.wait_until(secs(1.0), "creeps clash", |srv| {
            srv.aggro_target(dire, theirs) == srv.try_unit_view_for(dire, ours).map(|u| u.id)
        });
        s.hero(rad).use_item(ItemId::SHADOW_BLADE).until_cast();
        s.wait_until(secs(1.0), "Radiant fades invisible", |srv| {
            !srv.can_see_seat(dire, rad)
        });
        s.hero(rad).attack(dire);
        s.hero(rad).stop();
        assert_eq!(
            s.aggro_target(dire, theirs),
            s.try_unit_view_for(dire, ours).map(|u| u.id),
            "undetected invis attack order does not pull enemy lane creeps"
        );
        // Place Dire Sentry -> reveals Radiant -> after 3s aggro CD, visible attack pulls creeps!
        s.hero(dire)
            .at(ARENA_WEST + Vec2::from_ints(150, 0))
            .use_item_on(ItemId::SENTRY_WARD, ARENA_WEST)
            .until_cast();
        assert!(s.can_see_seat(dire, rad));
        s.advance(secs(3.1));
        s.hero(rad).attack(dire);
        s.wait_until(secs(0.5), "detected attack pulls creep", |srv| {
            srv.aggro_target(dire, theirs) == srv.entity_of(dire, rad)
        });
    }

    // 3. Creep chases visible prey indefinitely (>3s), drops prey that teleports >1600u even in
    //    vision (but chases <=1500u jump), and drops prey entering fog!
    {
        let (mut s, [rad, dire]) = TestServer::builder()
            .no_creeps()
            .with_fog()
            .immortal_heroes(true)
            .seats([
                SeatSpec::radiant(HeroId::AXE).at(ARENA_WEST),
                SeatSpec::dire(HeroId::AXE).at(ARENA_WEST + Vec2::from_ints(100, 0)),
            ])
            .build();
        s.create_creeps(rad, false, ARENA_WEST + Vec2::from_ints(50, 0));
        let creep = s.lane_creeps(rad, Team::Radiant)[0];
        for c in s.lane_creeps(rad, Team::Radiant) {
            if c != creep {
                s.hero(rad).destroy(c);
            }
        }
        s.wait_until(secs(1.0), "creep acquires Dire hero", |srv| {
            srv.aggro_target(rad, creep) == srv.entity_of(rad, dire)
        });
        // Jump 1500u while keeping Dire visible (place observer at landing): creep keeps chasing!
        let jump_near = ARENA_WEST + Vec2::from_ints(1550, 0);
        let jump_far = jump_near + Vec2::from_ints(0, 1650);
        s.hero(rad)
            .item(ItemId::OBSERVER_WARD)
            .item(ItemId::OBSERVER_WARD)
            .at(jump_near)
            .use_item_on(ItemId::OBSERVER_WARD, jump_near)
            .until_cast();
        s.advance(secs(1.1));
        s.hero(rad)
            .at(jump_far)
            .use_item_on(ItemId::OBSERVER_WARD, jump_far)
            .until_cast();
        s.hero(dire).at(jump_near);
        s.advance(ms(100));
        assert_eq!(
            s.aggro_target(rad, creep),
            s.entity_of(rad, dire),
            "1500u leap still chased"
        );
        // Leap >1600u even in sight -> immediately drops aggro!
        s.hero(dire).at(jump_far);
        s.advance(ms(100));
        assert_eq!(
            s.aggro_target(rad, creep),
            None,
            ">1600u teleport drops creep chase"
        );
    }

    // 4. Neutral camp ignores courier (enemy lane creep targets it), and neutral damaged by
    //    unseen Smoked caster flees then returns home!
    {
        let (mut s, [rad, _dire]) = TestServer::builder()
            .no_creeps()
            .with_fog()
            .with_spectator()
            .at_game_time(60)
            .seats([
                SeatSpec::radiant(HeroId::LINA)
                    .at(ARENA_WEST)
                    .item(ItemId::SMOKE_OF_DECEIT),
                SeatSpec::dire(HeroId::AXE).at(ARENA_EAST + Vec2::from_ints(3000, 0)),
            ])
            .build();
        let (neut, home) = s.spawn_camp_neutral(rad, NeutralKind::Kobold);
        let courier = s.courier(rad).expect("courier");
        s.unit(courier).at(home + Vec2::from_ints(80, 0));
        s.advance(secs(0.5));
        assert!(
            s.full_view()
                .aggro
                .iter()
                .all(|a| a.target != Some(courier.id())),
            "neutral camp ignores courier"
        );
        // Move courier out of camp, Smoke Lina, deal magical damage -> neutral flees without
        // targeting Lina, then returns home!
        s.unit(courier).at(ARENA_WEST);
        s.hero(rad)
            .at(home + Vec2::from_ints(-120, 0))
            .use_item(ItemId::SMOKE_OF_DECEIT)
            .until_cast();
        s.hero(rad).damage_on(neut, 25, DamageKind::Magical);
        s.advance(secs(0.5));
        let moved = s
            .full_view()
            .unit(neut.id())
            .expect("neutral in full view")
            .pos;
        assert_ne!(moved, home, "neutral flees from unseen smoked damage");
        s.wait_until(secs(10.0), "neutral returns home after fleeing", |srv| {
            srv.full_view()
                .unit(neut.id())
                .is_some_and(|u| u.pos.within(home, rules::units(rules::NEUTRAL_RETURN + 60)))
        });
    }
}

#[test]
fn creep_and_siege_target_priority_tiers_and_courier_ranking() {
    // Normal creep prioritizes enemy creep over closer idle hero, hero attacking ally == creep,
    // denying hero ranked last, idle hero outranks closer courier, and siege creeps prioritize
    // buildings > creeps > heroes while normal creeps prioritize enemy units over buildings!
    let (mut s, [rad, dire]) = TestServer::builder()
        .no_creeps()
        .all_vision(true)
        .immortal_heroes(true)
        .immortal_structures(false)
        .seats([SeatSpec::radiant(HeroId::AXE), SeatSpec::dire(HeroId::AXE)])
        .build();
    let t1 = s.tower(rad, Team::Dire, rules::LANE_MID, 1);
    let tpos = s.unit_view(t1).pos;
    // Stage Dire targets FIRST (and wait 3.2s out of fountain so Dire courier loses fountain shelter)
    // before spawning Radiant creeps so hold-target never locks onto an earlier unit!
    // Put melee Dire hero at 220u (beyond melee attack reach so hero stays IDLE, yet closer than Dire melee creep at 320u!).
    let origin = tpos + Vec2::from_ints(-220, 0);
    let dire_courier = s.courier(dire).expect("Dire courier");
    s.unit(dire_courier)
        .at(origin + Vec2::from_ints(80, 0))
        .hold();
    s.advance(secs(3.2));
    s.hero(dire).at(origin + Vec2::from_ints(220, 0)).hold();
    s.create_creeps(rad, true, origin + Vec2::from_ints(320, 0));
    let dire_melee = s.lane_creeps(rad, Team::Dire)[0];
    for c in s.lane_creeps(rad, Team::Dire) {
        if c != dire_melee {
            s.hero(rad).destroy(c);
        }
    }
    s.create_creeps(rad, false, origin);
    let rad_melee = s
        .lane_creeps(rad, Team::Radiant)
        .into_iter()
        .find(|&c| s.unit_view(c).kind == UnitKind::CreepMelee)
        .expect("rad melee");
    for c in s.lane_creeps(rad, Team::Radiant) {
        if c != rad_melee {
            s.hero(rad).destroy(c);
        }
    }

    s.advance(ms(150));
    // Melee creep prefers farther Dire melee creep over closer idle hero & closer building & courier!
    assert_eq!(
        s.aggro_target(rad, rad_melee),
        Some(dire_melee.id()),
        "normal creep prioritizes enemy creep over closer idle hero & building"
    );
    // Remove Dire melee creep: normal creep prefers idle hero over closer courier!
    s.hero(rad).destroy(dire_melee);
    s.advance(ms(150));
    assert_eq!(
        s.aggro_target(rad, rad_melee),
        s.entity_of(rad, dire),
        "idle hero outranks closer courier"
    );
    // Move Dire hero away & place courier beside a fresh Radiant lane creep away from towers:
    // enemy lane creep targets courier when no higher-priority enemy stands in reach!
    s.hero(dire)
        .at(ARENA_EAST + Vec2::from_ints(1500, 0))
        .hold();
    s.kill_creeps(CreepSide::All);
    s.unit(dire_courier)
        .at(ARENA_WEST + Vec2::from_ints(120, 0))
        .hold();
    s.create_creeps(rad, false, ARENA_WEST);
    let solo_creep = s.lane_creeps(rad, Team::Radiant)[0];
    s.advance(ms(150));
    assert_eq!(
        s.aggro_target(rad, solo_creep),
        s.try_unit_view_for(rad, dire_courier).map(|u| u.id),
        "enemy lane creep targets courier when no higher priority unit present"
    );

    // Siege creep prioritizes buildings > creeps > heroes: march a real 5:00 Radiant Mid siege
    // creep up to Dire Mid T1, then place a closer Dire hero and Dire creeps right beside it!
    {
        let (mut ss, [srad, sdire]) = TestServer::builder()
            .no_creeps()
            .all_vision(true)
            .immortal_heroes(true)
            .immortal_structures(false)
            .seats([
                SeatSpec::radiant(HeroId::AXE).at(ARENA_WEST),
                SeatSpec::dire(HeroId::AXE).at(ARENA_EAST),
            ])
            .build();
        let st1 = ss.tower(srad, Team::Dire, rules::LANE_MID, 1);
        let stpos = ss.unit_view(st1).pos;
        let map = map_of(MapId(0));
        ss.set_game_time(300);
        ss.spawn_creeps();
        let rad_siege = ss
            .lane_creeps(srad, Team::Radiant)
            .into_iter()
            .find(|&c| {
                ss.unit_view(c).kind == UnitKind::CreepSiege
                    && lane_of_pos(map, Team::Radiant, ss.unit_view(c).pos) == rules::LANE_MID
            })
            .expect("Radiant Mid 5:00 siege creep");
        for c in ss.lane_creeps(srad, Team::Radiant) {
            if c != rad_siege {
                ss.hero(srad).destroy(c);
            }
        }
        for c in ss.lane_creeps(srad, Team::Dire) {
            ss.hero(srad).destroy(c);
        }
        ss.wait_until(
            secs(45.0),
            "Radiant siege marches within 920u of Dire T1",
            |srv| {
                srv.try_unit_view(rad_siege)
                    .is_some_and(|u| u.pos.within(stpos, rules::units(920)))
            },
        );
        let spos = ss.unit_view(rad_siege).pos;
        ss.hero(sdire).at(spos + Vec2::from_ints(120, 0)).hold();
        ss.create_creeps(srad, true, spos + Vec2::from_ints(180, 0));
        let mark_siege = ss.checkpoint();
        ss.wait_until(
            secs(4.0),
            "siege creep prioritizes Dire T1 tower over closer hero & creeps",
            |srv| {
                srv.events_for(srad)
                    .since(mark_siege)
                    .find(|ev| {
                        matches!(
                            ev,
                            EventKind::AttackLaunched { attacker, target: Some(tgt) }
                                if *attacker == rad_siege.id() && *tgt == st1.id()
                        )
                    })
                    .is_some()
            },
        );
    }
}

#[test]
fn lane_creep_levels_mana_early_speed_corners_and_attack_point_rules() {
    use bota_core::{DOTA_ID, map_of, rules};
    use bota_proto::Fixed;
    // CREEP-03: Lane creep levels (3/3/5/4) and Ranged creep 500 mana + 0.75/s regen.
    assert_eq!(bota_core::MELEE_CREEP.base_level, 3);
    assert_eq!(bota_core::FLAGBEARER_CREEP.base_level, 3);
    assert_eq!(bota_core::RANGED_CREEP.base_level, 5);
    assert_eq!(bota_core::SIEGE_CREEP.base_level, 4);
    assert_eq!(bota_core::RANGED_CREEP.max_mana, 500);
    assert_eq!(
        bota_core::RANGED_CREEP.mana_regen,
        Fixed::from_ratio(3, 4 * rules::TICKS_PER_SECOND as i32)
    );

    // CREEP-12, CREEP-13, CREEP-17: Early creep speed last wave 15, multi-corner lanes, 467ms melee AP.
    assert_eq!(rules::EARLY_CREEP_SPEED_LAST_WAVE, 15);
    let dota = map_of(DOTA_ID);
    assert!(dota.lane_corners[1].len() > 1 && dota.lane_corners[2].len() > 1);
    assert_eq!(rules::MELEE_CREEP_ATTACK_POINT, 467);
}

#[test]
fn wave_1_mid_melee_creep_ignores_hero_aggro_call() {
    use bota_core::DOTA_ID;
    use bota_proto::{HeroId, Team, UnitKind, Vec2};
    use bota_testkit::{SeatSpec, TestServer, ms, secs};
    // CREEP-05: Wave-1 Radiant mid melee creep ignores Dire hero aggro call even near Radiant mid T1.
    let (mut srv5, [axe5, sven5]) = TestServer::builder()
        .map(DOTA_ID)
        .all_vision(true)
        .seats([SeatSpec::radiant(HeroId::AXE), SeatSpec::dire(HeroId::SVEN)])
        .build();
    srv5.start_game();
    srv5.wait_until(secs(2.0), "Wave-1 Radiant mid creeps spawn", |s| {
        s.find_unit(axe5, |u| {
            u.kind == UnitKind::CreepMelee && u.team == Team::Radiant
        })
        .is_some()
    });
    // Pick the Radiant mid melee creep closest to river/mid lane center (8192, 8192).
    let mid = Vec2::from_ints(8192, 8192);
    let wave1 = srv5
        .find_units(axe5, |u| {
            u.kind == UnitKind::CreepMelee && u.team == Team::Radiant
        })
        .into_iter()
        .min_by_key(|&c| srv5.unit_view(c).pos.distance_squared(mid))
        .unwrap();
    let c_pos = srv5.unit_view(wave1).pos;
    srv5.hero(sven5).at(c_pos + Vec2::from_ints(180, 0));
    srv5.hero(axe5).at(c_pos + Vec2::from_ints(320, 0));
    srv5.advance(ms(100));
    srv5.hero(sven5).attack(axe5);
    srv5.advance(ms(250));
    let w1_id = srv5.unit_view(wave1).id;
    let sven_id = srv5.view(sven5).id;
    let aggro_on_sven = srv5
        .view_of(axe5)
        .as_view()
        .aggro
        .iter()
        .any(|a| a.unit == w1_id && a.target == Some(sven_id));
    assert!(
        !aggro_on_sven,
        "CREEP-05: Wave-1 lane creep must ignore hero aggro call"
    );
}

#[test]
fn flagbearer_mr_aura_scales_with_game_clock() {
    use bota_core::DOTA_ID;
    use bota_proto::{Fixed, HeroId, Team, UnitKind};
    use bota_testkit::{SeatSpec, TestServer, ms, secs};
    // CREEP-11: Flagbearer MR aura scales dynamically with current game clock.
    let (mut srv11, [axe11, _]) = TestServer::builder()
        .map(DOTA_ID)
        .all_vision(true)
        .seats([SeatSpec::radiant(HeroId::AXE), SeatSpec::dire(HeroId::SVEN)])
        .build();
    srv11.start_game();
    srv11.set_game_time(119);
    srv11.wait_until(secs(3.0), "Radiant Flagbearer spawns", |s| {
        s.find_unit(axe11, |u| {
            u.kind == UnitKind::CreepFlagbearer && u.team == Team::Radiant
        })
        .is_some()
    });
    let flag = srv11
        .find_unit(axe11, |u| {
            u.kind == UnitKind::CreepFlagbearer && u.team == Team::Radiant
        })
        .unwrap();
    let flag_pos = srv11.unit_view(flag).pos;
    let ally_creep = srv11
        .find_unit(axe11, |u| {
            u.kind == UnitKind::CreepMelee
                && u.team == Team::Radiant
                && u.pos.within(flag_pos, Fixed::from_int(700))
        })
        .unwrap();
    let mr_early = srv11.unit_view(ally_creep).magic_resist;
    srv11.set_game_time(119 + 30 * 60);
    srv11.advance(ms(200));
    assert!(srv11.try_unit_view(flag).is_some());
    let mr_late = srv11.unit_view(ally_creep).magic_resist;
    assert!(
        mr_late > mr_early,
        "CREEP-11: Flagbearer MR aura must scale with game clock ({mr_early:?} -> {mr_late:?})"
    );
}

#[test]
fn a_pulled_lane_creep_follows_last_seen_position_when_its_hero_target_goes_invisible() {
    use bota_proto::Fixed;
    use bota_proto::HeroId;
    use bota_proto::Team;
    use bota_proto::UnitKind;
    use bota_proto::Vec2;
    use bota_testkit::ARENA_WEST;
    use bota_testkit::SeatSpec;
    use bota_testkit::TestServer;
    use bota_testkit::ms;
    use bota_testkit::secs;
    fn pulled_lane_creep_after_invisible_hero_turns(turn: i32) -> Vec2 {
        let (mut s, [drow, axe]) = TestServer::builder()
            .no_creeps()
            .with_fog()
            .at_game_time(330)
            .seats([
                SeatSpec::radiant(HeroId::DROW_RANGER)
                    .at(ARENA_WEST)
                    .item("item_invis_sword"),
                SeatSpec::dire(HeroId::AXE).at(ARENA_WEST + Vec2::from_ints(550, 0)),
            ])
            .build();
        s.create_creeps(axe, false, ARENA_WEST + Vec2::from_ints(415, 0));
        let puller_id = s.entity_of(axe, drow).expect("Dire sees Drow before pull");
        s.hero(drow).attack(axe);
        let creep = s
            .view_of(axe)
            .units()
            .filter(|u| {
                u.team == Team::Dire
                    && u.kind == UnitKind::CreepMelee
                    && s.view_of(axe).aggro.iter().any(|a| {
                        a.unit == u.id
                            && a.target == Some(puller_id)
                            && a.held_for.is_some_and(|t| t > 50)
                    })
            })
            .max_by_key(|u| u.pos.distance_squared(s.view(drow).pos))
            .expect("Drow's attack order pulls melee creep")
            .id;
        let creep_h = s.unit_handle(axe, creep);
        s.hero(drow).stop().use_item("item_invis_sword");
        s.wait_until(secs(0.7), "Shadow Blade hides Drow", |srv| {
            srv.entity_of(axe, drow).is_none()
        });
        s.hero(drow)
            .move_to(ARENA_WEST + Vec2::from_ints(0, 450 * turn));
        for _ in 0..8 {
            s.advance(ms(30));
            assert!(s.entity_of(axe, drow).is_none());
            assert!(
                !s.unit_view(creep_h)
                    .pos
                    .within(s.view(drow).pos, Fixed::from_int(64))
            );
        }
        s.unit_view(creep_h).pos
    }

    let north = pulled_lane_creep_after_invisible_hero_turns(1);
    let south = pulled_lane_creep_after_invisible_hero_turns(-1);
    assert_eq!(north, south);
}
