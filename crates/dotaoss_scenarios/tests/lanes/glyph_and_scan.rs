//! Glyph of Fortification and Scan E2E tests (verified against Dota 2 7.42a).

use dotaoss_client_sdk::IssuedOrder;
use dotaoss_core::admission::{UnknownReason, Verdict, scan_legality};
use dotaoss_core::{DOTA_ID, fountain_landing_aim, map_of, rules};
use dotaoss_proto::{
    AbilityId as Ab, DamageKind, EffectId as Ef, Fixed, HeroId, ItemId, RejectReason as Rj,
    ReplayRecord, RulePreset, RuneKind, ServerMsg, StatusFlags as Sf, Team, UnitKind as Uk, Vec2,
    encode_frame_to_vec,
};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{
    ARENA_EAST, ARENA_WEST, DurationExt, GlyphState, ScanState, Seat, SeatHandle, TestServer,
    UnitHandle,
};

const RIVER: Vec2 = Vec2::from_ints(7500, 7500);

fn offset(p: Vec2, dx: i32, dy: i32) -> Vec2 {
    p + Vec2::from_ints(dx, dy)
}

fn base(team: Team) -> Vec2 {
    fountain_landing_aim(map_of(DOTA_ID), team)
}

fn rad_glyph(s: &TestServer, seat: SeatHandle) -> GlyphState {
    s.glyph_state(seat, Team::Radiant).expect("glyph state")
}

fn rad_scan(s: &TestServer, seat: SeatHandle) -> ScanState {
    s.scan_state(seat, Team::Radiant).expect("scan state")
}

fn spawn_8_dummies(s: &mut TestServer, seat: SeatHandle, pos: Vec2) -> Vec<UnitHandle> {
    (0..8)
        .map(|n| {
            let d = s.spawn_demo_dummy(seat);
            s.unit(d).at(offset(pos, 360 + 20 * (n % 4), 40 * n));
            d
        })
        .collect()
}

fn fog_sf_duel(at_secs: u32) -> (TestServer, [SeatHandle; 2]) {
    TestServer::arena([
        Seat::rad(HeroId::SHADOW_FIEND).at(base(Team::Radiant)),
        Seat::dire(HeroId::SHADOW_FIEND).at(base(Team::Dire)),
    ])
    .with_fog()
    .at_game_time(at_secs)
    .build()
}

fn reject_glyph(s: &mut TestServer, seat: SeatHandle) {
    s.hero(seat)
        .try_seat_order(dotaoss_proto::SeatOrder::Glyph)
        .expect_rejected(Rj::OnCooldown);
}

fn reject_scan(s: &mut TestServer, seat: SeatHandle, at: Vec2) {
    s.hero(seat)
        .try_seat_order(dotaoss_proto::SeatOrder::Scan {
            at: dotaoss_proto::MapPos::clamped(at),
        })
        .expect_rejected(Rj::NoScanCharge);
}

fn volley_count(s: &mut TestServer, viewer: SeatHandle, tower: UnitHandle) -> usize {
    s.wait_until(2.s(), "old missiles clear", |s| {
        s.view_of(viewer)
            .projectiles
            .iter()
            .all(|p| p.source != Some(tower.id()))
    });
    s.wait_until(2.s(), "tower fires volley", |s| {
        s.view_of(viewer)
            .projectiles
            .iter()
            .any(|p| p.source == Some(tower.id()))
    });
    s.view_of(viewer)
        .projectiles
        .iter()
        .filter(|p| p.source == Some(tower.id()))
        .count()
}

#[test]
fn glyph_timing_charges_durations_privacy_and_no_building_fall_refresh() {
    let (mut s, [rad, dire]) = TestServer::arena([
        Seat::rad(HeroId::AXE).at(Vec2::from_ints(3000, 3000)),
        Seat::dire(HeroId::AXE).at(Vec2::from_ints(9000, 9000)),
    ])
    .with_fog()
    .immortal_structures(false)
    .build();
    let t1 = s.tower(rad, Team::Radiant, rules::LANE_TOP, 1);
    let t1_pos = s.unit_view(t1).pos;
    s.hero(dire).at(offset(t1_pos, 0, 650)).invulnerable(true);

    // Pregame: Glyph on cooldown until 3:00 post-horn (270s); still on cooldown 1s prior.
    let pre = rad_glyph(&s, rad);
    assert!(pre.charges == Some(0) && pre.ready_after.is_some_and(|d| d > 180.s()));
    reject_glyph(&mut s, rad);
    s.advance(pre.ready_after.unwrap().saturating_sub(1.s()));
    reject_glyph(&mut s, rad);

    s.wait_until(2.s(), "first Glyph charge", |s| {
        rad_glyph(s, rad).charges == Some(1)
    });
    let seen_creep = s.spawn_wave_creep_at(rad, false, offset(t1_pos, 0, 500));
    let hidden_creep = s
        .spawn_wave_creeps_at(rad, false, base(Team::Radiant))
        .into_iter()
        .find(|&c| c != seen_creep)
        .expect("fogged creep");
    let (ready, opp_pre) = (rad_glyph(&s, rad), rad_glyph(&s, dire));
    assert_eq!(
        (
            ready.charges,
            ready.ready_after,
            opp_pre.charges,
            opp_pre.ready_after
        ),
        (Some(1), Some(0.s()), None, None)
    );

    let t1_hp0 = s.unit_view(t1).hp;
    s.hero(dire).damage_on(t1, 100, DamageKind::Pure);
    assert_eq!(t1_hp0 - s.unit_view(t1).hp, 100);

    // Activate Glyph: structures 7s, existing creeps 3s, enemy sees active_for + visible Fortified only.
    s.hero(rad).glyph();
    let (own, opp) = (rad_glyph(&s, rad), rad_glyph(&s, dire));
    assert!(own.active && own.active_for > 6.5.s() && own.charges == Some(0));
    assert_eq!(
        (opp.active_for, opp.ready_after, opp.charges),
        (own.active_for, None, None)
    );
    for u in [t1, seen_creep] {
        assert!(
            s.try_unit_view_for(dire, u)
                .unwrap()
                .has_effect(Ef::FORTIFIED)
        );
    }
    assert!(!s.can_see(dire, hidden_creep));

    let (t1_hp, sc_hp) = (s.unit_view(t1).hp, s.unit_view(seen_creep).hp);
    s.hero(dire)
        .damage_on(t1, 100, DamageKind::Pure)
        .damage_on(seen_creep, 100, DamageKind::Pure);
    assert_eq!(
        (s.unit_view(t1).hp, s.unit_view(seen_creep).hp),
        (t1_hp, sc_hp)
    );

    s.advance(1.s());
    let before = s.lane_creeps(rad, Team::Radiant);
    let newborn = s
        .spawn_wave_creeps_at(rad, false, offset(t1_pos, 0, 480))
        .into_iter()
        .find(|c| !before.contains(c))
        .expect("newborn");
    let nb_hp = s.unit_view(newborn).hp;
    s.hero(dire).damage_on(newborn, 100, DamageKind::Pure);
    assert_eq!(nb_hp - s.unit_view(newborn).hp, 100);

    s.advance(2.2.s());
    s.expect_no_effect(seen_creep, Ef::FORTIFIED);
    let (sc_hp, t1_hp) = (s.unit_view(seen_creep).hp, s.unit_view(t1).hp);
    s.hero(dire)
        .damage_on(seen_creep, 100, DamageKind::Pure)
        .damage_on(t1, 100, DamageKind::Pure);
    assert_eq!(
        (sc_hp - s.unit_view(seen_creep).hp, s.unit_view(t1).hp),
        (100, t1_hp)
    );

    s.advance(4.s());
    s.expect_no_effect(t1, Ef::FORTIFIED);
    let t1_hp = s.unit_view(t1).hp;
    s.hero(dire).damage_on(t1, 100, DamageKind::Pure);
    assert_eq!(t1_hp - s.unit_view(t1).hp, 100);

    // 7.42a: destroying T1 does NOT refresh Glyph; Dire keeps its own charge.
    s.hero(dire).destroy(t1);
    s.advance(1.5.s());
    reject_glyph(&mut s, rad);
    s.hero(dire).glyph();
    assert!(s.glyph_state(dire, Team::Dire).unwrap().active);
}

#[test]
fn glyph_two_charges_six_minute_replenish_and_seven_second_lockout() {
    let (mut s, [rad, _]) =
        TestServer::arena([Seat::rad(HeroId::AXE), Seat::dire(HeroId::AXE)]).build();
    s.advance(rad_glyph(&s, rad).ready_after.unwrap());
    assert_eq!(rad_glyph(&s, rad).charges, Some(1));

    s.advance(359.s());
    assert_eq!(rad_glyph(&s, rad).charges, Some(1));
    s.wait_until(2.s(), "second Glyph charge", |s| {
        rad_glyph(s, rad).charges == Some(2)
    });
    s.advance(360.s());
    assert_eq!(rad_glyph(&s, rad).charges, Some(2));

    s.hero(rad).glyph();
    let after1 = rad_glyph(&s, rad);
    assert!(
        after1.charges == Some(1)
            && after1
                .ready_after
                .is_some_and(|d| d > 6.5.s() && d <= 7.s())
    );
    reject_glyph(&mut s, rad);

    s.advance(7.1.s());
    s.hero(rad).glyph();
    let after2 = rad_glyph(&s, rad);
    assert!(
        after2.charges == Some(0)
            && after2
                .ready_after
                .is_some_and(|d| d > 350.s() && d < 355.s())
    );
    s.advance(after2.ready_after.unwrap());
    assert_eq!(rad_glyph(&s, rad).charges, Some(1));
}

#[test]
fn glyphed_tower_multishot_counts_by_tier_and_enemy_count() {
    let arena = || {
        TestServer::arena([
            Seat::rad(HeroId::AXE),
            Seat::dire(HeroId::AXE).at(ARENA_EAST),
        ])
        .immortal_structures(false)
        .at_game_time(180)
        .build()
    };
    let (mut s, [rad, _]) = arena();
    let t2 = s.tower(rad, Team::Radiant, rules::LANE_MID, 2);
    let t2_pos = s.unit_view(t2).pos;
    let dummies = spawn_8_dummies(&mut s, rad, t2_pos);
    assert_eq!(volley_count(&mut s, rad, t2), 1, "T2 unglyphed");
    s.hero(rad).refresh().glyph();
    assert_eq!(volley_count(&mut s, rad, t2), 6, "T2 glyphed (8)");
    for &d in &dummies[3..] {
        s.unit(d).remove_hero();
    }
    assert_eq!(volley_count(&mut s, rad, t2), 3, "T2 glyphed (3)");

    for (tier, want) in [(1u8, 1usize), (4, 6)] {
        let (mut st, [r, _]) = arena();
        let tower = if tier == 4 {
            let t4s = st.tier4_towers(r, Team::Radiant);
            st.hero(r).destroy(t4s[1]);
            t4s[0]
        } else {
            st.tower(r, Team::Radiant, rules::LANE_MID, tier)
        };
        let pos = st.unit_view(tower).pos;
        st.hero(r).refresh().glyph();
        spawn_8_dummies(&mut st, r, pos);
        assert_eq!(volley_count(&mut st, r, tower), want, "tier {tier}");
    }
}

#[test]
fn glyphed_creep_tanks_tower_dive_until_hero_attacks_enemy() {
    let (mut s, [diver, foe]) =
        TestServer::arena([Seat::rad(HeroId::AXE), Seat::dire(HeroId::AXE)])
            .at_game_time(180)
            .build();
    let t1 = s.tower(foe, Team::Dire, rules::LANE_MID, 1);
    let tpos = s.unit_view(t1).pos;
    let creep = s.spawn_demo_melee_creep(diver, Team::Radiant, offset(tpos, -320, 0));
    s.unit(creep).hold();
    s.hero(foe).at(offset(tpos, -250, 260)).hold();
    let creep_id = s.try_unit_view_for(foe, creep).map(|u| u.id);
    s.wait_until(1.5.s(), "T1 targets creep", |s| {
        s.aggro_target(foe, t1) == creep_id
    });
    s.hero(diver)
        .at(offset(tpos, -380, 0))
        .hold()
        .refresh()
        .glyph();
    let (creep_hp, diver_hp) = (s.unit_view(creep).hp, s.view(diver).hp);
    s.advance(2.5.s());
    assert_eq!(
        (
            s.aggro_target(foe, t1),
            s.unit_view(creep).hp,
            s.view(diver).hp
        ),
        (creep_id, creep_hp, diver_hp)
    );

    s.hero(diver).attack(foe);
    s.wait_until(1.s(), "T1 switches onto diver", |s| {
        s.aggro_target(foe, t1) == s.entity_of(foe, diver)
    });
}

#[test]
fn scan_charges_schedule_shared_pool_dead_caster_spam_clamping_refresh_and_legality_parity() {
    let off_map = Vec2::from_ints(-20_000, 30_000);
    assert_eq!(dotaoss_proto::MapPos::new(off_map), None);
    let clamped = dotaoss_proto::MapPos::clamped(off_map).pos();
    assert_eq!(
        (clamped.x, clamped.y),
        (Fixed::ZERO, Fixed::from_int(rules::MAP_SIZE))
    );
    assert_eq!(
        scan_legality(None),
        Verdict::Unknown(UnknownReason::HiddenState)
    );

    let (mut s, [rad_a, rad_b, dire]) = TestServer::builder()
        .preset(RulePreset::SoloMid)
        .no_creeps()
        .with_fog()
        .seats([
            Seat::rad(HeroId::SHADOW_FIEND),
            Seat::rad(HeroId::AXE),
            Seat::dire(HeroId::SHADOW_FIEND),
        ])
        .build();
    let spot = Vec2::from_ints(8000, 8000);
    let scan_spot = dotaoss_proto::SeatOrder::Scan {
        at: dotaoss_proto::MapPos::clamped(spot),
    };
    let check_parity = |s: &TestServer, seat, team: Team, want: Verdict| {
        let client = scan_legality(s.view_of(seat).as_view().scan(team));
        let via_facts = s
            .session(seat)
            .admission_facts()
            .expect("admission facts")
            .admit_seat(scan_spot);
        let server = s.server_seat_admission(seat, scan_spot);
        assert_eq!(client, want);
        assert_eq!(via_facts, want);
        match (client, server) {
            (Verdict::Legal, Ok(())) => {}
            (Verdict::Illegal(r1), Err(r2)) => assert_eq!(r1, r2),
            other => panic!("scan legality parity mismatch: {other:?}"),
        }
    };

    reject_scan(&mut s, rad_a, spot);
    check_parity(&s, rad_a, Team::Radiant, Verdict::Illegal(Rj::NoScanCharge));
    s.set_game_time(119);
    reject_scan(&mut s, rad_a, spot);

    s.wait_for_game_clock(120, 2.s());
    check_parity(&s, rad_a, Team::Radiant, Verdict::Legal);
    check_parity(&s, dire, Team::Dire, Verdict::Legal);

    s.hero(rad_a).suicide();
    assert!(!s.is_alive(rad_a));
    s.hero(rad_a).scan(spot);
    let st = rad_scan(&s, rad_a);
    assert_eq!((st.charges, st.radars.len()), (0, 1));
    reject_scan(&mut s, rad_b, spot);
    check_parity(&s, rad_b, Team::Radiant, Verdict::Illegal(Rj::NoScanCharge));
    check_parity(&s, dire, Team::Dire, Verdict::Legal);

    s.hero(rad_a).respawn();
    s.set_game_time(120 + 210);
    assert_eq!(rad_scan(&s, rad_a).charges, 1);
    s.set_game_time(120 + 420);
    let full = rad_scan(&s, rad_a);
    assert_eq!((full.charges, full.next_charge_in), (2, None));
    s.set_game_time(120 + 900);
    assert_eq!(rad_scan(&s, rad_a).charges, 2);

    let first_use_clock = s.clock_secs();
    s.hero(rad_a).scan(spot);
    s.advance(4.s());
    s.hero(rad_b).scan(spot);
    let both = rad_scan(&s, rad_a);
    assert!(
        both.charges == 0
            && both
                .next_charge_in
                .is_some_and(|d| d > 204.s() && d < 207.s())
    );
    s.set_game_time((first_use_clock + 210) as u32);
    assert_eq!(rad_scan(&s, rad_a).charges, 1);

    s.advance(9.s());
    s.set_game_time((first_use_clock + 430) as u32);
    let orders: Vec<_> = (0..5)
        .map(|n| {
            (
                rad_a,
                IssuedOrder::seat(dotaoss_proto::SeatOrder::Scan {
                    at: dotaoss_proto::MapPos::clamped(Vec2::from_ints(8000 + 10 * n, 8000)),
                }),
            )
        })
        .collect();
    assert_eq!(
        s.step_seat_orders_raw(&orders)[rad_a.index()],
        vec![Rj::NoScanCharge; 3]
    );
    assert_eq!(rad_scan(&s, rad_a).radars.len(), 2);

    s.hero(rad_a).refresh();
    let r1 = rad_scan(&s, rad_a);
    assert!(r1.charges == 1 && r1.next_charge_in.is_some());
    s.hero(rad_a).refresh();
    let r2 = rad_scan(&s, rad_a);
    assert_eq!((r2.charges, r2.next_charge_in), (2, None));
    s.hero(rad_a).refresh();
    assert_eq!(rad_scan(&s, rad_a).charges, 2);
}

#[test]
fn scan_detection_matrix_hull_boundary_roshan_pit_and_negative_controls() {
    let (mut s, [rad, dire]) = fog_sf_duel(340);
    let scan_once = |s: &mut TestServer, at: Vec2| -> bool {
        if rad_scan(s, rad).radars.len() >= 3 {
            s.advance(9.s());
        }
        s.hero(rad).refresh().scan(at);
        rad_scan(s, rad).radars.last().unwrap().found
    };

    let dpos = s.view(dire).pos;
    assert!(
        !s.can_see(rad, dire)
            && scan_once(&mut s, offset(dpos, 924, 0))
            && !scan_once(&mut s, offset(dpos, 925, 0))
    );

    s.hero(rad).invulnerable(true).at(offset(dpos, -220, -220));
    assert!(s.can_see(rad, dire) && scan_once(&mut s, dpos));
    s.hero(rad).at(base(Team::Radiant)).invulnerable(false);

    let pit = map_of(DOTA_ID).boss_zones.first().expect("Roshan pit");
    let n = pit.corners.len() as i64;
    let pit_mid = Vec2 {
        x: Fixed {
            raw: (pit.corners.iter().map(|c| i64::from(c.x.raw)).sum::<i64>() / n) as i32,
        },
        y: Fixed {
            raw: (pit.corners.iter().map(|c| i64::from(c.y.raw)).sum::<i64>() / n) as i32,
        },
    };
    s.hero(dire).at(pit_mid);
    let pit_pos = s.view(dire).pos;
    assert!(scan_once(&mut s, pit_pos));

    // 1500 apart, beyond auto-attack acquisition: an attack would break the invisibility.
    s.hero(dire).at(offset(ARENA_WEST, 1500, 0));
    s.hero(rad).at(ARENA_WEST);
    s.grant_rune(dire, RuneKind::Invisibility);
    s.wait_until(3.s(), "Dire invisible", |s| !s.can_see(rad, dire));
    let invis_pos = s.view(dire).pos;
    assert!(scan_once(&mut s, invis_pos));

    s.hero(dire).at(base(Team::Dire)).item(ItemId::MANTA);
    let illu_spot = s.view(dire).pos;
    let _ = s.spawn_manta_illusions(dire);
    s.hero(dire).at(base(Team::Radiant));
    assert!(scan_once(&mut s, illu_spot));

    s.hero(dire).at(base(Team::Dire));
    let own_pos = s.view(rad).pos;
    assert!(!scan_once(&mut s, own_pos));

    s.advance(9.s());
    s.hero(dire)
        .item(ItemId::CYCLONE)
        .use_item_on(ItemId::CYCLONE, dire)
        .until_cast();
    assert!(s.view(dire).is_invulnerable());
    let inv_pos = s.view(dire).pos;
    assert!(!scan_once(&mut s, inv_pos));
    s.wait_status_end(dire, Sf::INVULNERABLE);

    let death_pos = s.view(dire).pos;
    s.hero(dire).suicide();
    assert!(!s.is_alive(dire) && s.try_view(dire).is_none() && !scan_once(&mut s, death_pos));
    s.hero(dire).respawn();

    s.hero(dire).at(ARENA_EAST).item(ItemId::AEGIS).suicide();
    assert!(
        !s.is_alive(dire) && s.player(dire).is_reincarnating() && !scan_once(&mut s, ARENA_EAST)
    );
    s.wait_for_respawn(dire, 6.s());

    s.hero(dire).at(Vec2::from_ints(3000, 3000));
    let base_mid = Vec2 {
        x: (map_of(DOTA_ID).fountains[1].x + base(Team::Dire).x) / Fixed::from_int(2),
        y: (map_of(DOTA_ID).fountains[1].y + base(Team::Dire).y) / Fixed::from_int(2),
    };
    assert!(!scan_once(&mut s, base_mid));
}

#[test]
fn scan_nine_looks_over_eight_seconds_tracks_movement() {
    let (mut s, [rad, dire]) = fog_sf_duel(340);
    let spot = s.view(dire).pos;
    s.hero(rad).refresh().scan(spot);
    let mut results = vec![rad_scan(&s, rad).radars[0].found];
    for sec in 1..=8 {
        if sec == 3 {
            s.hero(dire).at(offset(spot, -2500, 0));
        } else if sec == 6 {
            s.hero(dire).at(spot);
        }
        if sec == 8 {
            s.wait_until(1.s(), "final look", |s| {
                rad_scan(s, rad)
                    .radars
                    .first()
                    .is_some_and(|r| r.remaining.is_zero())
            });
        } else {
            s.advance(1.s());
        }
        results.push(rad_scan(&s, rad).radars[0].found);
    }
    assert_eq!(
        results,
        vec![true, true, true, false, false, false, true, true, true]
    );
    s.wait_until(0.5.s(), "radar ends", |s| {
        rad_scan(s, rad).radars.is_empty()
    });
}

#[test]
fn scan_privacy_spectator_visibility_replay_determinism_and_zero_leak_to_scanned_side() {
    let has_rad_radar = |v: &dotaoss_proto::WorldView| {
        v.scan(Team::Radiant)
            .is_some_and(|sc| !sc.radars.is_empty())
    };
    let run_case = |off: Option<Vec2>| -> (Vec<Vec<u8>>, Vec<Vec<u8>>, usize, usize) {
        let (mut s, [rad, dire]) = TestServer::builder()
            .preset(RulePreset::SoloMid)
            .with_fog()
            .with_replay_parity()
            .with_spectator()
            .seats([
                Seat::rad(HeroId::SHADOW_FIEND),
                Seat::dire(HeroId::SHADOW_FIEND),
            ])
            .build();
        s.hero(dire).at(base(Team::Dire));
        s.set_game_time(120);
        assert!(rad_scan(&s, rad).radars.is_empty());
        let before_len = s.history(rad).len();
        if let Some(d) = off {
            let at = s.view(dire).pos + d;
            s.step_seat_orders_raw(&[(
                rad,
                IssuedOrder::seat(dotaoss_proto::SeatOrder::Scan {
                    at: dotaoss_proto::MapPos::clamped(at),
                }),
            )]);
        } else {
            s.step_seat_orders_raw(&[]);
        }
        s.advance(12.s());

        let rad_scans = s.history(rad)[before_len..]
            .iter()
            .filter(|v| has_rad_radar(v))
            .count();
        assert_eq!(
            s.history(dire)[before_len..]
                .iter()
                .filter(|v| v.scan(Team::Radiant).is_some())
                .count(),
            0
        );
        let dire_live: Vec<Vec<u8>> = s
            .history(dire)
            .iter()
            .map(|v| encode_frame_to_vec(v).unwrap())
            .chain(
                s.events_for(dire)
                    .all()
                    .map(|e| encode_frame_to_vec(&e.kind).unwrap()),
            )
            .collect();
        let mut replay_scans = 0usize;
        let replay_dire: Vec<Vec<u8>> = s
            .recorded_tape()
            .iter()
            .filter_map(|rec| {
                let ReplayRecord::Msg(msg) = rec else {
                    return None;
                };
                let filtered = match msg {
                    ServerMsg::Spectate(full) => {
                        if has_rad_radar(&full.view) {
                            replay_scans += 1;
                        }
                        let mut f = full.clone();
                        f.view.scans.clear();
                        f.view.order_delays.clear();
                        ServerMsg::Spectate(f)
                    }
                    other => other.clone(),
                };
                Some(encode_frame_to_vec(&filtered).unwrap())
            })
            .collect();
        (dire_live, replay_dire, rad_scans, replay_scans)
    };

    let (none_live, none_rep, none_rad, none_rep_scans) = run_case(None);
    let (hit_live, hit_rep, hit_rad, hit_rep_scans) = run_case(Some(Vec2::from_ints(0, 0)));
    let (hit2_live, hit2_rep, hit2_rad, _) = run_case(Some(Vec2::from_ints(0, 0)));
    let (miss_live, miss_rep, miss_rad, miss_rep_scans) = run_case(Some(Vec2::from_ints(5000, 0)));

    assert_eq!((none_rad, none_rep_scans), (0, 0));
    assert!(hit_rad > 0 && hit_rep_scans > 0 && miss_rad > 0 && miss_rep_scans > 0);
    assert_eq!(
        (hit_rad, &hit_live, &hit_rep),
        (hit2_rad, &hit2_live, &hit2_rep)
    );
    assert!(
        hit_live == miss_live
            && hit_live == none_live
            && hit_rep == none_rep
            && miss_rep == none_rep
    );
}

#[test]
fn scan_detects_spirit_bear_and_spirit_bear_breaks_smoke() {
    let (mut s, [axe, ld]) = TestServer::arena([
        Seat::rad(HeroId::AXE).item("item_smoke_of_deceit"),
        Seat::dire(HeroId::LONE_DRUID)
            .at(ARENA_EAST)
            .level(7)
            .max_abilities(),
    ])
    .build();
    s.start_game();
    s.hero(axe).refresh();
    s.hero(ld).cast(Ab::SPIRIT_BEAR);
    let bear = s.wait_spawn(ld, "Dire Spirit Bear", |u| u.kind == Uk::CreepHero);
    s.hero(ld).at(Vec2::from_ints(15_000, 15_000));
    s.unit(bear).at(RIVER);
    s.clear_events();
    s.hero(axe).scan(RIVER);
    s.wait_until(1.5.s(), "Scan detects Bear", |s| {
        rad_scan(s, axe).radars.iter().any(|r| r.found)
    });
    s.unit(bear).at(Vec2::from_ints(15_000, 15_000));
    s.hero(axe)
        .use_item("item_smoke_of_deceit")
        .until_effect(axe, Ef::RUNE_DISGUISE);
    s.unit(bear).at(offset(ARENA_WEST, 500, 0));
    s.wait_effect_end(axe, Ef::RUNE_DISGUISE);
}

#[test]
fn a_second_glyph_in_one_tick_is_refused_against_the_first_glyphs_cooldown() {
    use dotaoss_client_sdk::IssuedOrder;
    use dotaoss_proto::HeroId;
    use dotaoss_proto::MapId;
    use dotaoss_proto::RejectReason;
    use dotaoss_proto::Team;
    use dotaoss_testkit::DurationExt;
    use dotaoss_testkit::Seat;
    use dotaoss_testkit::TestServer;

    let (mut s, [rad]) = TestServer::builder()
        .map(MapId(1))
        .no_creeps()
        .rule(|r| r.pregame_ticks = dotaoss_proto::Ticks::ZERO)
        .seats([Seat::rad(HeroId::SHADOW_FIEND)])
        .build();
    let rad_charges = |s: &TestServer| {
        s.view_of(rad)
            .glyphs
            .iter()
            .find(|g| g.team == Team::Radiant)
            .unwrap()
            .charges
    };
    s.wait_until(550.s(), "2 Glyph charges", |s| rad_charges(s) == Some(2));

    let glyph = IssuedOrder::seat(dotaoss_proto::SeatOrder::Glyph);
    assert_eq!(
        s.step_seat_orders_raw(&[(rad, glyph.clone()), (rad, glyph.clone())])[0],
        [RejectReason::OnCooldown]
    );
    assert_eq!(rad_charges(&s), Some(1));

    s.advance(6.5.s());
    assert_eq!(
        s.step_seat_orders_raw(&[(rad, glyph.clone())])[0],
        [RejectReason::OnCooldown]
    );
    s.advance(0.6.s());
    assert!(s.step_seat_orders_raw(&[(rad, glyph)])[0].is_empty());
    assert_eq!(rad_charges(&s), Some(0));
}
