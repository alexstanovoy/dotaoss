//! Glyph of Fortification and Scan E2E tests (verified against Dota 2 7.42a).

use bota_client_core::IssuedOrder;
use bota_client_core::order_legality::{UnknownReason, Verdict, scan_legality};
use bota_core::{DOTA_ID, fountain_landing_aim, map_of, rules};
use bota_proto::{
    DamageKind, EffectId, EventKind, Fixed, HeroId, ItemId, Order, RejectReason, ReplayRecord,
    RulePreset, RuneKind, ServerMsg, Team, Vec2, encode_frame_to_vec,
};
use bota_testkit::{ARENA_EAST, ARENA_WEST, SeatSpec, TestServer, ms, secs};

#[test]
fn glyph_timing_charges_durations_privacy_and_no_building_fall_refresh() {
    let (mut s, [rad, dire]) = TestServer::builder()
        .no_creeps()
        .with_fog()
        .immortal_structures(false)
        .seats([
            SeatSpec::radiant(HeroId::AXE).at(Vec2::from_ints(3000, 3000)),
            SeatSpec::dire(HeroId::AXE).at(Vec2::from_ints(9000, 9000)),
        ])
        .build();
    let t1 = s.tower(rad, Team::Radiant, rules::LANE_TOP, 1);
    let t1_pos = s.unit_view(t1).pos;
    // Place Dire straight north of Radiant Top T1 along top lane (invulnerable during the 270s
    // wait) so Dire has unobstructed vision of T1 and `seen_creep`, while `hidden_creep` is in fog.
    s.hero(dire)
        .at(t1_pos + Vec2::from_ints(0, 650))
        .invulnerable(true);

    // 1. Pregame: Glyph is on cooldown (first charge arrives at 3:00 post-horn = 270s real time).
    let pre = s.glyph_state(rad, Team::Radiant).expect("own glyph");
    assert_eq!(pre.charges, Some(0));
    assert!(pre.ready_after.is_some_and(|d| d > secs(180.0)));
    s.hero(rad)
        .try_order(Order::Glyph)
        .expect_rejected(RejectReason::OnCooldown);

    // Just before 3:00 post-horn: still on cooldown.
    let wait_until_1s_before = s
        .glyph_state(rad, Team::Radiant)
        .unwrap()
        .ready_after
        .unwrap()
        .saturating_sub(secs(1.0));
    s.advance(wait_until_1s_before);
    s.hero(rad)
        .try_order(Order::Glyph)
        .expect_rejected(RejectReason::OnCooldown);

    // At 3:00 post-horn: 1 charge ready; Dire cannot see Radiant's charges/cooldown.
    s.wait_until(secs(2.0), "first Glyph charge arrives", |srv| {
        srv.glyph_state(rad, Team::Radiant)
            .is_some_and(|g| g.charges == Some(1))
    });
    // Spawn `seen_creep` right in front of Dire and `hidden_creep` back at Radiant base in fog.
    s.create_creeps(rad, false, t1_pos + Vec2::from_ints(0, 500));
    let seen_creep = s.lane_creeps(rad, Team::Radiant)[0];
    for c in s.lane_creeps(rad, Team::Radiant) {
        if c != seen_creep {
            s.hero(rad).destroy(c);
        }
    }
    s.create_creeps(rad, false, radiant_base());
    let hidden_creep = s
        .lane_creeps(rad, Team::Radiant)
        .into_iter()
        .find(|&c| c != seen_creep)
        .expect("fogged Radiant creep");
    let ready = s.glyph_state(rad, Team::Radiant).expect("own glyph");
    assert_eq!(ready.charges, Some(1));
    assert_eq!(ready.ready_after, Some(secs(0.0)));
    let dire_view_of_rad = s.glyph_state(dire, Team::Radiant).expect("enemy glyph");
    assert_eq!(dire_view_of_rad.charges, None);
    assert_eq!(dire_view_of_rad.ready_after, None);

    // Before Glyph: structures and lane creeps take damage normally.
    let t1_hp0 = s.unit_view(t1).hp;
    s.hero(dire).damage_on(t1, 100, DamageKind::Pure);
    assert_eq!(t1_hp0 - s.unit_view(t1).hp, 100);

    // Activate Glyph: structures protected 7s, existing lane creeps protected 3s; enemy sees
    // active_for & EffectId::FORTIFIED on visible units (never on fogged units), never cooldown.
    s.hero(rad).glyph();
    let own = s.glyph_state(rad, Team::Radiant).expect("own glyph");
    let opp = s.glyph_state(dire, Team::Radiant).expect("enemy glyph");
    assert!(own.active && own.active_for > secs(6.5));
    assert_eq!(own.charges, Some(0));
    assert_eq!(opp.active_for, own.active_for);
    assert_eq!(opp.ready_after, None);
    assert_eq!(opp.charges, None);

    assert!(
        s.try_unit_view_for(dire, t1)
            .expect("Dire sees T1")
            .has_effect(EffectId::FORTIFIED)
    );
    assert!(
        s.try_unit_view_for(dire, seen_creep)
            .expect("Dire sees creep")
            .has_effect(EffectId::FORTIFIED)
    );
    assert!(
        !s.can_see_unit(dire, hidden_creep),
        "fogged creep stays hidden during Glyph"
    );

    // Protected T1 and existing creep take 0 damage; newly spawned creep does NOT get fortified!
    let t1_hp = s.unit_view(t1).hp;
    let sc_hp = s.unit_view(seen_creep).hp;
    s.hero(dire).damage_on(t1, 100, DamageKind::Pure);
    s.hero(dire).damage_on(seen_creep, 100, DamageKind::Pure);
    assert_eq!(s.unit_view(t1).hp, t1_hp, "glyphed tower takes 0");
    assert_eq!(s.unit_view(seen_creep).hp, sc_hp, "glyphed creep takes 0");

    s.advance(secs(1.0));
    let before_ids: Vec<_> = s.lane_creeps(rad, Team::Radiant);
    s.create_creeps(rad, false, t1_pos + Vec2::from_ints(0, 480));
    let newborn = s
        .lane_creeps(rad, Team::Radiant)
        .into_iter()
        .find(|c| !before_ids.contains(c))
        .expect("newly spawned creep");
    let nb_hp = s.unit_view(newborn).hp;
    s.hero(dire).damage_on(newborn, 100, DamageKind::Pure);
    assert_eq!(
        nb_hp - s.unit_view(newborn).hp,
        100,
        "creep spawned after Glyph activation does not receive Fortified"
    );

    // After 3s: creep fortification expires, structure fortification still holds!
    s.advance(secs(2.2));
    assert!(!s.unit_view(seen_creep).has_effect(EffectId::FORTIFIED));
    let sc_hp = s.unit_view(seen_creep).hp;
    s.hero(dire).damage_on(seen_creep, 100, DamageKind::Pure);
    assert_eq!(
        sc_hp - s.unit_view(seen_creep).hp,
        100,
        "creep vulnerable after 3s"
    );
    let t1_hp = s.unit_view(t1).hp;
    s.hero(dire).damage_on(t1, 100, DamageKind::Pure);
    assert_eq!(
        s.unit_view(t1).hp,
        t1_hp,
        "structure still protected at 3.2s"
    );

    // After 7s total: structure fortification expires.
    s.advance(secs(4.0));
    assert!(!s.unit_view(t1).has_effect(EffectId::FORTIFIED));
    let t1_hp = s.unit_view(t1).hp;
    s.hero(dire).damage_on(t1, 100, DamageKind::Pure);
    assert_eq!(
        t1_hp - s.unit_view(t1).hp,
        100,
        "structure vulnerable after 7s"
    );

    // 7.42a: destroying T1 does NOT refresh Glyph cooldown!
    s.hero(dire).destroy(t1);
    s.advance(secs(1.5));
    s.hero(rad)
        .try_order(Order::Glyph)
        .expect_rejected(RejectReason::OnCooldown);

    // Dire has its own independent Glyph charge.
    s.hero(dire).glyph();
    assert!(s.glyph_state(dire, Team::Dire).expect("Dire glyph").active);
}

#[test]
fn glyph_two_charges_six_minute_replenish_and_seven_second_lockout() {
    let (mut s, [rad, _dire]) = TestServer::builder()
        .no_creeps()
        .all_vision(true)
        .seats([SeatSpec::radiant(HeroId::AXE), SeatSpec::dire(HeroId::AXE)])
        .build();
    // Advance to first charge at 3:00 post-horn (270s total sim time from pregame start).
    let to_first = s
        .glyph_state(rad, Team::Radiant)
        .unwrap()
        .ready_after
        .unwrap();
    s.advance(to_first);
    assert_eq!(s.glyph_state(rad, Team::Radiant).unwrap().charges, Some(1));

    // Second charge arrives 6 minutes after first (at 9:00 = 360s later), capped at 2.
    s.advance(secs(359.0));
    assert_eq!(s.glyph_state(rad, Team::Radiant).unwrap().charges, Some(1));
    s.wait_until(secs(2.0), "second Glyph charge arrives", |srv| {
        srv.glyph_state(rad, Team::Radiant)
            .is_some_and(|g| g.charges == Some(2))
    });
    assert_eq!(s.glyph_state(rad, Team::Radiant).unwrap().charges, Some(2));
    s.advance(secs(360.0));
    assert_eq!(
        s.glyph_state(rad, Team::Radiant).unwrap().charges,
        Some(2),
        "capped at 2"
    );

    // Spend first charge: 1 charge remains, 7s lockout between uses, 6m replenish starts.
    s.hero(rad).glyph();
    let after1 = s.glyph_state(rad, Team::Radiant).unwrap();
    assert_eq!(after1.charges, Some(1));
    assert!(
        after1
            .ready_after
            .is_some_and(|d| d > secs(6.5) && d <= secs(7.0))
    );
    s.hero(rad)
        .try_order(Order::Glyph)
        .expect_rejected(RejectReason::OnCooldown);

    // Wait 7s lockout -> spend 2nd charge -> 0 charges, replenish stays anchored to first use!
    s.advance(secs(7.1));
    s.hero(rad).glyph();
    let after2 = s.glyph_state(rad, Team::Radiant).unwrap();
    assert_eq!(after2.charges, Some(0));
    assert!(
        after2
            .ready_after
            .is_some_and(|d| d > secs(350.0) && d < secs(355.0)),
        "second use must not restart the 360s replenish timer started at first use: {after2:?}"
    );
    let rem = after2.ready_after.unwrap();
    s.advance(rem);
    assert_eq!(
        s.glyph_state(rad, Team::Radiant).unwrap().charges,
        Some(1),
        "charge returns 360s after first use"
    );
}

#[test]
fn glyphed_tier2_plus_towers_multishot_six_targets_tier1_shoots_one_and_creep_tanks_dive() {
    // 1. Multishot volley counts: T2 unglyphed=1, T2 glyphed (8 enemies)=6, T2 glyphed (3)=3,
    //    T4 glyphed (8)=6, T1 glyphed (8)=1.
    for (tier, glyphed, enemies, want) in [
        (2u8, false, 8usize, 1usize),
        (2, true, 8, 6),
        (2, true, 3, 3),
        (4, true, 8, 6),
        (1, true, 8, 1),
    ] {
        let (mut s, [rad, _dire]) = TestServer::builder()
            .no_creeps()
            .all_vision(true)
            .immortal_structures(false)
            .at_game_time(180)
            .seats([
                SeatSpec::radiant(HeroId::AXE).at(ARENA_WEST),
                SeatSpec::dire(HeroId::AXE).at(ARENA_EAST),
            ])
            .build();
        let tower = if tier == 4 {
            let t4s = s.tier4_towers(rad, Team::Radiant);
            s.hero(rad).destroy(t4s[1]);
            t4s[0]
        } else {
            s.tower(rad, Team::Radiant, rules::LANE_MID, tier)
        };
        let tpos = s.unit_view(tower).pos;
        if glyphed {
            s.hero(rad).refresh().glyph();
        }
        // Spawn `enemies` Target Dummies in tower attack range.
        for n in 0..enemies {
            let d = s.spawn_demo_dummy(rad);
            s.unit(d)
                .at(tpos + Vec2::from_ints(360 + 20 * (n as i32 % 4), 40 * (n as i32)));
        }
        s.wait_until(secs(2.0), "tower fires volley", |srv| {
            srv.view_of(rad)
                .projectiles
                .iter()
                .any(|p| p.source == Some(tower.id()))
        });
        let flying = s
            .view_of(rad)
            .projectiles
            .iter()
            .filter(|p| p.source == Some(tower.id()))
            .count();
        assert_eq!(
            flying, want,
            "tier={tier} glyphed={glyphed} enemies={enemies}: expected {want} missiles, got {flying}"
        );
    }

    // 2. Glyphed creep tanks Dire T1 for a diving Radiant hero until the diver attacks Dire hero.
    {
        let (mut s, [diver, foe]) = TestServer::builder()
            .no_creeps()
            .all_vision(true)
            .at_game_time(180)
            .seats([SeatSpec::radiant(HeroId::AXE), SeatSpec::dire(HeroId::AXE)])
            .build();
        let t1 = s.tower(foe, Team::Dire, rules::LANE_MID, 1);
        let tpos = s.unit_view(t1).pos;
        s.hero(diver).at(ARENA_WEST);
        s.hero(diver)
            .demo_spawn_unit(bota_proto::DemoUnit::LaneCreep {
                kind: bota_proto::UnitKind::CreepMelee,
                tier: bota_proto::CreepTier::Normal,
            });
        let creep = s.require_unit(diver, |u| u.kind == bota_proto::UnitKind::CreepMelee);
        if s.unit_view(creep).team != Team::Radiant {
            s.unit(creep).demo_swap_team();
        }
        s.unit(creep).at(tpos + Vec2::from_ints(-320, 0)).hold();
        s.hero(foe).at(tpos + Vec2::from_ints(-250, 260)).hold();
        s.wait_until(secs(1.5), "T1 targets creep", |srv| {
            srv.aggro_target(foe, t1) == srv.try_unit_view_for(foe, creep).map(|u| u.id)
        });
        s.hero(diver).at(tpos + Vec2::from_ints(-380, 0)).hold();
        s.hero(diver).refresh().glyph();
        let creep_hp = s.unit_view(creep).hp;
        let diver_hp = s.view(diver).hp;
        s.advance(secs(2.5));
        assert_eq!(
            s.aggro_target(foe, t1),
            s.try_unit_view_for(foe, creep).map(|u| u.id),
            "tower keeps hitting glyphed creep"
        );
        assert_eq!(
            s.unit_view(creep).hp,
            creep_hp,
            "glyphed creep takes 0 damage"
        );
        assert_eq!(s.view(diver).hp, diver_hp, "diver stays untouched");

        // Diver attacks enemy hero under tower -> aggro switches onto diver!
        s.hero(diver).attack(foe);
        s.wait_until(secs(1.0), "T1 switches onto diving hero", |srv| {
            srv.aggro_target(foe, t1) == srv.entity_of(foe, diver)
        });
    }
}

fn dire_base() -> Vec2 {
    fountain_landing_aim(map_of(DOTA_ID), Team::Dire)
}

fn radiant_base() -> Vec2 {
    fountain_landing_aim(map_of(DOTA_ID), Team::Radiant)
}

#[test]
fn scan_charges_schedule_shared_pool_dead_caster_spam_clamping_refresh_and_legality_parity() {
    // 1. Off-map Scan clamping.
    let Order::Scan { at } = bota_core::order_on_map(Order::Scan {
        at: Vec2::from_ints(-20_000, 30_000),
    }) else {
        panic!("expected Scan");
    };
    assert_eq!(
        (at.x, at.y),
        (Fixed::ZERO, Fixed::from_int(rules::MAP_SIZE))
    );
    assert_eq!(
        scan_legality(None),
        Verdict::Unknown(UnknownReason::HiddenState)
    );

    // 2. Schedule: no charge before 120s post-horn; 1st at 120s; 2nd 210s later (330s), capped at 2.
    let (mut s, [rad_a, rad_b, dire]) = TestServer::builder()
        .preset(RulePreset::SoloMid)
        .no_creeps()
        .with_fog()
        .seats([
            SeatSpec::radiant(HeroId::SHADOW_FIEND),
            SeatSpec::radiant(HeroId::AXE),
            SeatSpec::dire(HeroId::SHADOW_FIEND),
        ])
        .build();
    let spot = Vec2::from_ints(8000, 8000);
    let check_scan_parity = |srv: &TestServer, seat, team: Team, want: Verdict| {
        let client = scan_legality(srv.session(seat).scan(team).as_ref());
        let server = srv.server_admission(seat, None, Order::Scan { at: spot }, false);
        assert_eq!(client, want, "client scan_legality for {team:?}");
        match (client, server) {
            (Verdict::Legal, Ok(())) => {}
            (Verdict::Illegal(r1), Err(r2)) => assert_eq!(r1, r2),
            other => panic!("scan legality parity mismatch: {other:?}"),
        }
    };
    s.hero(rad_a)
        .try_order(Order::Scan { at: spot })
        .expect_rejected(RejectReason::NoScanCharge);
    check_scan_parity(
        &s,
        rad_a,
        Team::Radiant,
        Verdict::Illegal(RejectReason::NoScanCharge),
    );

    s.set_game_time(119);
    s.hero(rad_a)
        .try_order(Order::Scan { at: spot })
        .expect_rejected(RejectReason::NoScanCharge);

    s.wait_for_game_clock(120, secs(2.0));
    check_scan_parity(&s, rad_a, Team::Radiant, Verdict::Legal);
    check_scan_parity(&s, dire, Team::Dire, Verdict::Legal);

    // Dead hero's seat CAN still scan!
    s.hero(rad_a).suicide();
    assert!(!s.is_alive(rad_a));
    s.hero(rad_a).scan(spot);
    let st = s.scan_state(rad_a, Team::Radiant).expect("Radiant scan");
    assert_eq!((st.charges, st.radars.len()), (0, 1));
    // Teammate rad_b shares the same team pool (0 charges), while Dire keeps its own charge.
    s.hero(rad_b)
        .try_order(Order::Scan { at: spot })
        .expect_rejected(RejectReason::NoScanCharge);
    check_scan_parity(
        &s,
        rad_b,
        Team::Radiant,
        Verdict::Illegal(RejectReason::NoScanCharge),
    );
    check_scan_parity(&s, dire, Team::Dire, Verdict::Legal);

    // Wait 210s recharge -> 1 charge arrives; wait another 210s -> 2 charges, capped at 2.
    s.hero(rad_a).respawn();
    s.set_game_time(120 + 210);
    assert_eq!(s.scan_state(rad_a, Team::Radiant).unwrap().charges, 1);
    s.set_game_time(120 + 420);
    let full = s.scan_state(rad_a, Team::Radiant).unwrap();
    assert_eq!((full.charges, full.next_charge_in), (2, None));
    s.set_game_time(120 + 900);
    assert_eq!(s.scan_state(rad_a, Team::Radiant).unwrap().charges, 2);

    // Spending from full starts 210s timer; spending 2nd while running does NOT restart it.
    let first_use_clock = s.clock_secs();
    s.hero(rad_a).scan(spot);
    s.advance(secs(4.0));
    s.hero(rad_b).scan(spot);
    let after_both = s.scan_state(rad_a, Team::Radiant).unwrap();
    assert_eq!(after_both.charges, 0);
    assert!(
        after_both
            .next_charge_in
            .is_some_and(|d| d > secs(204.0) && d < secs(207.0)),
        "second spend keeps first wait: {after_both:?}"
    );
    s.set_game_time((first_use_clock + 210) as u32);
    assert_eq!(s.scan_state(rad_a, Team::Radiant).unwrap().charges, 1);

    // Spam 5 scans in one tick with 2 charges -> 2 accepted, 3 rejected with NoScanCharge.
    s.advance(secs(9.0)); // let earlier radars finish so max-active-radar cap doesn't block
    s.set_game_time((first_use_clock + 430) as u32);
    let orders: Vec<_> = (0..5)
        .map(|n| {
            (
                rad_a,
                IssuedOrder::hero(Order::Scan {
                    at: Vec2::from_ints(8000 + 10 * n, 8000),
                }),
            )
        })
        .collect();
    let rej = s.step_seat_orders_raw(&orders);
    assert_eq!(rej[rad_a.index()], vec![RejectReason::NoScanCharge; 3]);
    assert_eq!(s.scan_state(rad_a, Team::Radiant).unwrap().radars.len(), 2);

    // Cheat::Refresh adds 1 charge per use to both sides (capped at 2) and restarts wait.
    s.hero(rad_a).refresh();
    assert_eq!(s.scan_state(rad_a, Team::Radiant).unwrap().charges, 1);
    assert!(
        s.scan_state(rad_a, Team::Radiant)
            .unwrap()
            .next_charge_in
            .is_some()
    );
    s.hero(rad_a).refresh();
    let max2 = s.scan_state(rad_a, Team::Radiant).unwrap();
    assert_eq!((max2.charges, max2.next_charge_in), (2, None));
    s.hero(rad_a).refresh();
    assert_eq!(s.scan_state(rad_a, Team::Radiant).unwrap().charges, 2);
}

#[test]
fn scan_detection_matrix_hull_boundary_roshan_pit_and_nine_looks_over_eight_seconds() {
    let (mut s, [rad, dire]) = TestServer::builder()
        .no_creeps()
        .with_fog()
        .at_game_time(340)
        .seats([
            SeatSpec::radiant(HeroId::SHADOW_FIEND).at(radiant_base()),
            SeatSpec::dire(HeroId::SHADOW_FIEND).at(dire_base()),
        ])
        .build();
    let scan_once = |srv: &mut TestServer, at: Vec2| -> bool {
        if srv
            .scan_state(rad, Team::Radiant)
            .is_some_and(|st| st.radars.len() >= 3)
        {
            srv.advance(secs(9.0));
        }
        srv.hero(rad).refresh();
        srv.hero(rad).scan(at);
        let st = srv.scan_state(rad, Team::Radiant).expect("scan state");
        st.radars.last().expect("radar").found
    };

    // 1. Fogged enemy hero & hull boundary (900 + 24 = 924 inside; 925 outside).
    let dpos = s.view(dire).pos;
    assert!(!s.can_see_seat(rad, dire), "Dire hero is in fog");
    assert!(
        scan_once(&mut s, dpos + Vec2::from_ints(924, 0)),
        "924u (900+hull) found"
    );
    assert!(
        !scan_once(&mut s, dpos + Vec2::from_ints(925, 0)),
        "925u missed"
    );

    // 2. Visible enemy hero & fountain interior (non-invulnerable) & Roshan pit centroid.
    s.hero(rad)
        .invulnerable(true)
        .at(dpos + Vec2::from_ints(-220, -220));
    assert!(s.can_see_seat(rad, dire));
    assert!(scan_once(&mut s, dpos), "visible hero found");
    s.hero(rad).at(radiant_base()).invulnerable(false);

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
    assert!(scan_once(&mut s, pit_pos), "hero inside Roshan pit found");

    // 3. Invisible enemy hero (Invisibility rune) IS found by Scan!
    s.hero(dire).at(ARENA_EAST);
    s.hero(rad).at(ARENA_WEST);
    s.hero(dire).demo_rune(RuneKind::Invisibility);
    let rune_id = s
        .view_of(dire)
        .rune_of_kind(RuneKind::Invisibility)
        .expect("invis rune")
        .id;
    s.hero(dire).take(bota_proto::Target::Unit(rune_id));
    s.wait_until(secs(3.0), "Dire hero fades invisible", |srv| {
        !srv.can_see_seat(rad, dire)
    });
    let invis_pos = s.view(dire).pos;
    assert!(scan_once(&mut s, invis_pos), "invisible hero found by Scan");

    // 4. Enemy illusions ARE found by Scan even after real hero teleports away.
    s.hero(dire).at(dire_base());
    let illu_spot = s.view(dire).pos;
    s.hero(dire)
        .item(ItemId::MANTA)
        .use_item(ItemId::MANTA)
        .until_cast();
    s.wait_until(secs(0.5), "Manta illusions spawn at dire_base", |srv| {
        !srv.find_units(dire, |u| u.is_illusion).is_empty()
    });
    s.hero(dire).at(radiant_base());
    assert!(
        scan_once(&mut s, illu_spot),
        "enemy illusions found by Scan"
    );

    // 5. Negative controls: own hero, invulnerable hero, dead/respawning/Aegis-reincarnating hero,
    //    couriers/creeps/wards/buildings are NEVER found!
    s.hero(dire).at(dire_base());
    let own_pos = s.view(rad).pos;
    assert!(!scan_once(&mut s, own_pos), "own hero not found");

    // Invulnerable hero (e.g. Eul's Cyclone invulnerability / fountain respawn invulnerability).
    // Clear active radars first so scan_once runs immediately while Cyclone (2.5s) is active.
    s.advance(secs(9.0));
    s.hero(dire)
        .item(ItemId::CYCLONE)
        .use_item_on(ItemId::CYCLONE, dire)
        .until_cast();
    assert!(s.view(dire).is_invulnerable(), "Dire hero is invulnerable");
    let inv_pos = s.view(dire).pos;
    assert!(!scan_once(&mut s, inv_pos), "invulnerable hero not found");
    s.advance(secs(3.0)); // let Cyclone end

    // Dead / waiting to respawn + hero has map position only while alive.
    let death_pos = s.view(dire).pos;
    s.hero(dire).suicide();
    assert!(!s.is_alive(dire) && s.try_view(dire).is_none());
    assert!(
        !scan_once(&mut s, death_pos),
        "dead/respawning hero not found"
    );
    s.hero(dire).respawn();

    // Aegis reincarnation: hero disappears off map & Scan misses during 5s reincarnate window.
    s.hero(dire).at(ARENA_EAST).item(ItemId::AEGIS).suicide();
    assert!(!s.is_alive(dire) && s.player(dire).is_reincarnating());
    assert!(
        !scan_once(&mut s, ARENA_EAST),
        "reincarnating hero not found"
    );
    s.wait_for_respawn(dire, secs(6.0));
    assert!(s.is_alive(dire));

    // Buildings, couriers, creeps, wards only (enemy hero moved far away).
    s.hero(dire).at(Vec2::from_ints(3000, 3000));
    let base_mid = Vec2 {
        x: (map_of(DOTA_ID).fountains[1].x + dire_base().x) / Fixed::from_int(2),
        y: (map_of(DOTA_ID).fountains[1].y + dire_base().y) / Fixed::from_int(2),
    };
    assert!(
        !scan_once(&mut s, base_mid),
        "buildings/couriers/creeps/wards do not trigger Scan"
    );

    // 6. Nine looks over 8 seconds (at 0s, 1s, ..., 8s): transitions true -> false -> true, then ends!
    s.advance(secs(9.0)); // expire earlier radars
    s.hero(dire).at(dire_base());
    let spot = s.view(dire).pos;
    let mark = s.checkpoint();
    s.hero(rad).refresh().scan(spot);
    let mut results = vec![s.scan_state(rad, Team::Radiant).unwrap().radars[0].found];
    for sec in 1..=8 {
        if sec == 3 {
            s.hero(dire).at(spot - Vec2::from_ints(2500, 0));
        }
        if sec == 6 {
            s.hero(dire).at(spot);
        }
        if sec == 8 {
            // Advance 0.95s so the 9th look at t=8.0s hasn't been retired yet, then check final tick!
            s.advance(secs(1.0));
            let last_found = s
                .events_for(rad)
                .since(mark)
                .all()
                .filter_map(|e| match &e.kind {
                    EventKind::Scan { radars, .. } => radars.first().map(|r| r.found),
                    _ => None,
                })
                .last()
                .expect("final scan look");
            results.push(last_found);
        } else {
            s.advance(secs(1.0));
            results.push(s.scan_state(rad, Team::Radiant).unwrap().radars[0].found);
        }
    }
    assert_eq!(
        results,
        vec![true, true, true, false, false, false, true, true, true],
        "9 looks at 0..=8s track enemy leaving at 3s and returning at 6s"
    );
    s.advance(ms(100));
    assert!(
        s.scan_state(rad, Team::Radiant).unwrap().radars.is_empty(),
        "radar ends cleanly after 9th look"
    );
}

#[test]
fn scan_privacy_spectator_visibility_replay_determinism_and_zero_leak_to_scanned_side() {
    let run_case = |offset: Option<Vec2>| -> (Vec<Vec<u8>>, Vec<Vec<u8>>, usize, usize) {
        let (mut s, [rad, dire]) = TestServer::builder()
            .preset(RulePreset::SoloMid)
            .with_fog()
            .with_replay_parity()
            .with_spectator()
            .seats([
                SeatSpec::radiant(HeroId::SHADOW_FIEND),
                SeatSpec::dire(HeroId::SHADOW_FIEND),
            ])
            .build();
        s.hero(dire).at(dire_base());
        s.set_game_time(120);
        // Before any scan, zero Scan events are emitted.
        assert!(
            s.events_for(rad)
                .find(|ev| matches!(ev, EventKind::Scan { .. }))
                .is_none()
        );
        let mark = s.checkpoint();
        if let Some(off) = offset {
            let at = s.view(dire).pos + off;
            s.step_seat_orders_raw(&[(rad, IssuedOrder::hero(Order::Scan { at }))]);
        } else {
            s.step_seat_orders_raw(&[]);
        }
        s.advance(secs(12.0));

        let rad_scans = s
            .events_for(rad)
            .since(mark)
            .all()
            .filter(|e| {
                matches!(
                    e.kind,
                    EventKind::Scan {
                        team: Team::Radiant,
                        ..
                    }
                )
            })
            .count();
        let dire_scans = s
            .events_for(dire)
            .since(mark)
            .all()
            .filter(|e| matches!(e.kind, EventKind::Scan { .. }))
            .count();
        assert_eq!(dire_scans, 0, "scanned side never receives EventKind::Scan");

        // Dire's live snapshots + events encoded as wire bytes.
        let dire_live: Vec<Vec<u8>> = s
            .history(dire)
            .iter()
            .map(|v| encode_frame_to_vec(v).expect("encode view"))
            .chain(
                s.events_for(dire)
                    .all()
                    .map(|e| encode_frame_to_vec(&e.kind).expect("encode event")),
            )
            .collect();

        // Replay POV for Dire (excluding Scan events, Orders, and order_delays).
        let replay_dire: Vec<Vec<u8>> = s
            .recorded_tape()
            .iter()
            .filter_map(|rec| {
                let ReplayRecord::Msg(msg) = rec else {
                    return None;
                };
                let filtered = match msg {
                    ServerMsg::Events { tick, events } => {
                        let kept: Vec<_> = events
                            .iter()
                            .filter(|k| !matches!(k, EventKind::Scan { .. }))
                            .cloned()
                            .collect();
                        if kept.is_empty() {
                            return None;
                        }
                        ServerMsg::Events {
                            tick: *tick,
                            events: kept,
                        }
                    }
                    ServerMsg::Snapshot { view } => {
                        let mut v = view.clone();
                        v.order_delays.clear();
                        ServerMsg::Snapshot { view: v }
                    }
                    other => other.clone(),
                };
                Some(encode_frame_to_vec(&filtered).expect("encode record"))
            })
            .collect();

        let replay_scan_events = s
            .recorded_tape()
            .iter()
            .filter_map(|r| match r {
                ReplayRecord::Msg(ServerMsg::Events { events, .. }) => Some(events),
                _ => None,
            })
            .flatten()
            .filter(|k| {
                matches!(
                    k,
                    EventKind::Scan {
                        team: Team::Radiant,
                        ..
                    }
                )
            })
            .count();

        (dire_live, replay_dire, rad_scans, replay_scan_events)
    };

    let (none_live, none_rep, none_rad, none_rep_scans) = run_case(None);
    let (hit_live, hit_rep, hit_rad, hit_rep_scans) = run_case(Some(Vec2::from_ints(0, 0)));
    let (hit2_live, hit2_rep, hit2_rad, _) = run_case(Some(Vec2::from_ints(0, 0)));
    let (miss_live, miss_rep, miss_rad, miss_rep_scans) = run_case(Some(Vec2::from_ints(5000, 0)));

    assert_eq!(none_rad, 0);
    assert_eq!(none_rep_scans, 0);
    assert!(hit_rad > 0 && hit_rep_scans > 0);
    assert!(miss_rad > 0 && miss_rep_scans > 0);
    // Determinism: identical scans produce identical counts and bytes.
    assert_eq!(
        (hit_rad, &hit_live, &hit_rep),
        (hit2_rad, &hit2_live, &hit2_rep)
    );
    // Zero information leak: scanned side's live stream & replay POV are byte-for-byte identical
    // regardless of whether Radiant never scanned, scanned and hit, or scanned and missed!
    assert_eq!(
        hit_live, miss_live,
        "live Dire stream must not depend on scan hit/miss"
    );
    assert_eq!(
        hit_live, none_live,
        "live Dire stream must not reveal a scan occurred"
    );
    assert_eq!(
        hit_rep, none_rep,
        "Dire replay POV must match unscanned match"
    );
    assert_eq!(
        miss_rep, none_rep,
        "Dire replay POV must match unscanned match on miss"
    );
}

#[test]
fn scan_detects_spirit_bear_and_spirit_bear_breaks_smoke() {
    use bota_proto::{AbilityId, EffectId, EventKind, HeroId, Order, UnitKind, Vec2};
    use bota_testkit::{ARENA_EAST, ARENA_WEST, SeatSpec, TestServer, item, ms, secs};
    const RIVER: Vec2 = Vec2::from_ints(7500, 7500);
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
}
