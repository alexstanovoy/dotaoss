//! Protocol-only E2E tests for world-level view contracts:
//! channel bounds, client fact events & fog permissions, forced movement arcs,
//! objective readiness & click legality parity, position discontinuities,
//! summon/illusion lifetimes, and snapshot `skipped_ticks` decode bounds.

use dotaoss_scenarios::Build as _;
use dotaoss_scenarios::ServerKits as _;
use std::time::Duration;

use dotaoss_core::admission::{UnknownReason, Verdict};
use dotaoss_core::{DOTA_ID, DOTA_TWIN_GATES, map_of, max_channel_ticks, rules};
use dotaoss_proto::{
    AbilityId as Ab, AbilitySlot, ActionPhase, Angle, Beat, Cheat, ControlKind as Ck,
    EffectId as Ef, EffectView, EntityId, EventKind, Fixed, FlightEnd, ForcedPhase as Fp, HeroId,
    Inflictor, ItemId, ItemSlot, MAX_DECODED_BYTES, MAX_PAYLOAD_LEN, ObjectiveKind,
    ObjectiveReadiness, ObjectiveSet, Order, RejectReason as Rj, RelocationCause as Rc, RulePreset,
    ServerMsg, SkippedTick, SlotId, StatusFlags as Sf, TalentSlot, Target, Team, UnitActionView,
    UnitKind as Uk, Vec2, ZoneShape, decode_payload, encode_frame_to_vec,
};
use dotaoss_testkit::{
    ARENA_WEST, Checkpoint, DurationExt, Seat, SeatHandle, TestServer, UnitHandle, offset,
};

const MID: Vec2 = Vec2::from_ints(7500, 7500);
const LOCKED: Option<ObjectiveReadiness> = Some(ObjectiveReadiness {
    radiant: false,
    dire: false,
});
const BOTH_READY: Option<ObjectiveReadiness> = Some(ObjectiveReadiness {
    radiant: true,
    dire: true,
});
const RAD_READY: Option<ObjectiveReadiness> = Some(ObjectiveReadiness {
    radiant: true,
    dire: false,
});
const DIRE_READY: Option<ObjectiveReadiness> = Some(ObjectiveReadiness {
    radiant: false,
    dire: true,
});

// =========================================================================
// 1. Channels & Bounds
// =========================================================================

fn channel_arena(
    solo_mid: bool,
    hero: HeroId,
    ally: Option<HeroId>,
) -> (TestServer, Vec<SeatHandle>) {
    let mut specs = vec![
        Seat::rad(hero)
            .at(MID)
            .level(30)
            .max_abilities()
            .scepter()
            .shard()
            .refresh(),
        Seat::dire(HeroId::PUDGE).at(offset(MID, 220, 0)).level(30),
    ];
    if let Some(a) = ally {
        specs.push(Seat::rad(a).at(offset(MID, 120, 0)));
    }
    let mut b = TestServer::builder().arena_defaults().immortal_heroes(true);
    if solo_mid {
        b = b.preset(RulePreset::SoloMid);
    }
    let (mut s, seats) = b.seats_vec(specs).build();
    for t in 0..TalentSlot::COUNT {
        s.hero(seats[0]).talent(TalentSlot::new(t).expect("slot"));
    }
    s.hero(seats[0]).refresh();
    (s, seats)
}

fn observe_channel(
    s: &mut TestServer,
    caster: SeatHandle,
    foe: SeatHandle,
    ab: Ab,
    target: Target,
    min_elapsed: u32,
) {
    let slot = s.view(caster).ability_slot(ab);
    s.hero(caster).order(Order::Cast { slot, target });
    let hides = matches!(ab, Ab::TRICKS_OF_THE_TRADE | Ab::PHASE_SHIFT);
    let max_dur = (f64::from(max_channel_ticks(ab).min(600)) / 30.0 + 2.0).s();
    let (start_t, c_slot) = (
        s.game_time(),
        SlotId::new(caster.index() as u8).expect("slot"),
    );
    let (mut max_own, mut max_enemy, mut started) = (0u32, 0u32, false);
    while s.game_time() - start_t < max_dur {
        s.advance(50.ms());
        let own_tick = s.view_of(caster).tick;
        let own_ch = s
            .try_view(caster)
            .and_then(|u| u.action)
            .filter(|a| a.phase == ActionPhase::Channel);
        let foe_v = s.view_of(foe);
        let foe_tick = foe_v.tick;
        let foe_bodies: Vec<_> = foe_v
            .units()
            .filter(|u| u.owner == Some(c_slot) && u.kind == Uk::Hero)
            .collect();
        if let Some(ch) = own_ch
            && ch.inflictor == Some(Inflictor::Ability(ab))
        {
            started = true;
            let elapsed = (ch.phase_zero.until(own_tick) / Beat::PER_TICK) as u32;
            max_own = max_own.max(elapsed);
            if hides {
                assert!(
                    foe_v.player(c_slot).unwrap().unit.is_none() && foe_bodies.is_empty(),
                    "{ab:?}: hidden leaked"
                );
            }
        } else if started {
            break;
        }
        if let Some(el) = foe_bodies
            .iter()
            .filter_map(|u| u.action)
            .filter(|ch| {
                ch.phase == ActionPhase::Channel && ch.inflictor == Some(Inflictor::Ability(ab))
            })
            .map(|ch| (ch.phase_zero.until(foe_tick) / Beat::PER_TICK) as u32)
            .max()
        {
            max_enemy = max_enemy.max(el);
        }
    }
    assert!(
        max_own >= min_elapsed,
        "{ab:?}: own {max_own} < {min_elapsed}"
    );
    if hides {
        assert_eq!(max_enemy, 0, "{ab:?}: enemy channel elapsed");
    } else {
        assert!(
            max_enemy >= min_elapsed,
            "{ab:?}: enemy {max_enemy} < {min_elapsed}"
        );
    }
}

#[test]
fn channels_talented_ultimates_validate_own_and_enemy_views() {
    #[derive(Clone, Copy)]
    enum Aim {
        Enemy,
        Ally,
        Ground(i32),
        None,
    }
    for (hero, ab, aim, min_el) in [
        (HeroId::SHADOW_SHAMAN, Ab::SHACKLES, Aim::Enemy, 160),
        (HeroId::RIKI, Ab::TRICKS_OF_THE_TRADE, Aim::Ally, 80),
        (HeroId::WARLOCK, Ab::UPHEAVAL, Aim::Ground(200), 460),
        (HeroId::PRIMAL_BEAST, Ab::PULVERIZE, Aim::Enemy, 55),
        (HeroId::PUCK, Ab::PHASE_SHIFT, Aim::None, 85),
        (HeroId::LICH, Ab::SINISTER_GAZE, Aim::Ground(220), 50),
        (HeroId::BANE, Ab::FIENDS_GRIP, Aim::Enemy, 160),
        (HeroId::PUDGE, Ab::DISMEMBER, Aim::Enemy, 70),
        (HeroId::CHEN, Ab::HAND_OF_GOD, Aim::None, 165),
    ] {
        let ally = matches!(aim, Aim::Ally).then_some(HeroId::SVEN);
        let (mut s, st) = channel_arena(true, hero, ally);
        let target = match aim {
            Aim::Enemy => Target::Unit(s.entity_of(st[0], st[1]).unwrap()),
            Aim::Ally => Target::Unit(s.entity_of(st[0], st[2]).unwrap()),
            Aim::Ground(dx) => Target::Pos(offset(MID, dx, 0)),
            Aim::None => Target::None,
        };
        observe_channel(&mut s, st[0], st[1], ab, target, min_el);
    }
}

#[test]
fn channels_outpost_teleport_and_fiends_gate_warp() {
    let (mut s, st) = channel_arena(false, HeroId::TINKER, None);
    let outpost = s.require_unit(st[0], |u| u.team == Team::Radiant && u.kind == Uk::Outpost);
    let target = Target::Unit(s.unit_view(outpost).id);
    observe_channel(&mut s, st[0], st[1], Ab::KEEN_TELEPORT, target, 95);

    let (mut s, st) = channel_arena(false, HeroId::ABYSSAL_UNDERLORD, None);
    s.hero(st[0])
        .cast_on(Ab::DARK_PORTAL, offset(MID, 2000, 0))
        .until_cast();
    let portal = s.wait_spawn(st[0], "near Fiend's Gate opens", |u| {
        u.kind == Uk::TwinGate && u.team == Team::Radiant && u.pos.within(MID, Fixed::from_int(500))
    });
    let portal_id = s.unit_view(portal).id;
    s.hero(st[0]).order(Order::Move {
        target: dotaoss_proto::NavTarget::Unit(portal_id),
    });
    let (mut max_warp, start) = (0u32, s.game_time());
    while s.game_time() - start < 3.6.s() {
        s.advance(50.ms());
        let now = s.view_of(st[0]).tick;
        if let Some(ch) = s.view(st[0]).action
            && ch.phase == ActionPhase::Channel
            && ch.inflictor == Some(Inflictor::Ability(Ab::TWIN_GATE_WARP))
        {
            let elapsed = (ch.phase_zero.until(now) / Beat::PER_TICK) as u32;
            max_warp = max_warp.max(elapsed);
        }
    }
    assert!(
        max_warp >= 75,
        "Fiend's Gate warp reached {max_warp} (< 75)"
    );
}

#[test]
fn channels_edda_rank5_gaze_validation_boundary_and_orb_casts() {
    let (mut s, st) = channel_arena(true, HeroId::LICH, None);
    s.hero(st[0])
        .item(ItemId::ELDWURMS_EDDA)
        .consume_edda(Ab::SINISTER_GAZE);
    assert_eq!(s.view(st[0]).ability_level(Ab::SINISTER_GAZE), Some(5));
    let foe = Target::Pos(offset(MID, 220, 0));
    observe_channel(&mut s, st[0], st[1], Ab::SINISTER_GAZE, foe, 65);

    let (mut s, st) = channel_arena(true, HeroId::SHADOW_SHAMAN, None);
    let (bound, uid) = (max_channel_ticks(Ab::SHACKLES), s.view(st[0]).id);
    s.advance(Duration::from_secs(u64::from(bound) / 30 + 2));
    let ingest = |elapsed: u32| {
        let mut view = s.view_of(st[0]).as_view().clone();
        view.tick = view.tick.saturating_add(dotaoss_proto::Ticks::new(1));
        let began = dotaoss_proto::Tick::new(view.tick.index().saturating_sub(elapsed));
        let h = view.units.iter_mut().find(|u| u.id == uid).unwrap();
        h.statuses.bits |= Sf::CHANNELLING;
        h.action = Some(UnitActionView {
            began,
            phase: ActionPhase::Channel,
            phase_zero: Beat::at(began),
            inflictor: Some(Inflictor::Ability(Ab::SHACKLES)),
        });
        let tick = view.tick;
        let team = view.viewer.unwrap_or(Team::Radiant);
        s.session(st[0]).clone().ingest(
            ServerMsg::Tick(Box::new(dotaoss_proto::SideRecord::new(
                tick,
                team,
                view,
                Vec::new(),
                Vec::new(),
            ))),
            &mut (),
        )
    };
    ingest(bound).expect("elapsed == bound accepted");
    let err = ingest(bound + 1).expect_err("elapsed > bound rejected");
    assert!(
        err.to_string()
            .contains("is outside its declared duration or lacks its channel status")
    );

    for (hero, ab) in [
        (HeroId::OBSIDIAN_DESTROYER, Ab::ARCANE_ORB),
        (HeroId::SILENCER, Ab::GLAIVES_OF_WISDOM),
    ] {
        let (mut s, st) = channel_arena(true, hero, None);
        s.hero(st[0]).cast_on(ab, st[1]).until_damage_on(st[1]);
    }
}

// =========================================================================
// 2. Client Facts (Ground Zones, Skillshots, Cast Geometry, Wards, Death Pose, Disjoint)
// =========================================================================

fn caster_room(hero: HeroId) -> (TestServer, [SeatHandle; 2]) {
    TestServer::builder()
        .no_creeps()
        .day()
        .with_replay_parity()
        .seats([
            Seat::rad(hero).at(MID).facing(offset(MID, 500, 0)).level(6),
            Seat::dire(HeroId::AXE).at(Vec2::from_ints(10300, 8500)),
        ])
        .build()
}

fn cast_geom(
    s: &TestServer,
    seat: SeatHandle,
    ab: Ab,
) -> (Option<Vec2>, Option<EntityId>, Option<Angle>, Option<u8>) {
    s.events_for(seat)
        .all()
        .find_map(|ev| match &ev.kind {
            EventKind::AbilityCast {
                ability,
                point,
                target,
                facing,
                level,
                audience: None,
                ..
            } if *ability == ab => Some((*point, target.as_deref().copied(), *facing, *level)),
            _ => None,
        })
        .expect("visible cast")
}

#[test]
fn client_facts_arena_of_blood_ground_zone_and_fog() {
    let (mut s, [mars, dire]) = caster_room(HeroId::MARS);
    let center = offset(MID, 300, 0);
    s.hero(mars)
        .learn(Ab::ARENA_OF_BLOOD, 1)
        .cast_on(Ab::ARENA_OF_BLOOD, center)
        .until_cast();
    let zone = *s
        .view_of(mars)
        .ground_zones
        .iter()
        .find(|z| z.inflictor == Inflictor::Ability(Ab::ARENA_OF_BLOOD))
        .expect("Arena zone");
    assert_eq!(
        (zone.at, zone.shape),
        (center, ZoneShape::Circle { radius: 550 })
    );
    assert!(
        zone.remaining.count() > 150
            && zone.remaining.count() <= 165
            && zone.formation.count() <= 3
    );
    assert_eq!(s.ground_zone_count(dire, Ab::ARENA_OF_BLOOD), 0);
}

fn wait_ability_proj(
    s: &mut TestServer,
    seat: SeatHandle,
    mark: Checkpoint,
    ab: Ab,
) -> (EntityId, Vec2, Fixed, Angle) {
    let ev = s.wait_event(seat, mark, "ability projectile launches", |e| {
        matches!(e, EventKind::ProjectileLaunched { inflictor: Some(Inflictor::Ability(id)), .. } if *id == ab)
    });
    match ev.kind {
        EventKind::ProjectileLaunched {
            missile,
            from,
            speed,
            facing,
            ..
        } => (missile, from, speed, facing),
        _ => unreachable!(),
    }
}

#[test]
fn client_facts_linear_skillshots_launch_pace_and_expiry() {
    for (hero, ab, speed) in [
        (HeroId::MARS, Ab::MARS_SPEAR, 1400),
        (HeroId::MIRANA, Ab::SACRED_ARROW, 900),
        (HeroId::PUDGE, Ab::MEAT_HOOK, 1600),
    ] {
        let (mut s, [c, d]) = caster_room(hero);
        let aim = offset(MID, 300, 0);
        s.hero(c).learn(ab, 1);
        let mark = s.checkpoint();
        s.hero(c).cast_on(ab, aim);
        let (missile, _, pace, facing) = wait_ability_proj(&mut s, c, mark, ab);
        assert_eq!((pace, facing), (Fixed::from_int(speed), Angle::default()));
        let p = *s
            .view_of(c)
            .projectile(missile)
            .expect("published projectile");
        assert_eq!(
            (p.inflictor, p.team, p.homing, p.target, p.pos.y),
            (
                Some(Inflictor::Ability(ab)),
                Team::Radiant,
                false,
                None,
                aim.y
            )
        );
        assert!(
            s.view_of(d)
                .projectiles
                .iter()
                .all(|q| q.inflictor != p.inflictor)
        );
        s.wait_until(6.s(), "skillshot expires", |srv| {
            srv.view_of(c).projectile(missile).is_none()
        });
        let ended = s.events_for(c).since(mark).all().filter(|ev| {
            matches!(ev.kind, EventKind::ProjectileEnded { missile: m, target: None, reason: FlightEnd::Expired, .. } if m == missile)
        }).count();
        assert_eq!(ended, 1);
    }
}

#[test]
fn client_facts_cast_geometry_fog_permissions_ground_and_unit_targeted() {
    let aim = offset(MID, 300, 0);
    let (mut s, [mars, dire]) = TestServer::builder()
        .no_creeps()
        .night()
        .with_replay_parity()
        .seats([
            Seat::rad(HeroId::MARS)
                .at(MID)
                .facing(offset(MID, 500, 0))
                .level(6)
                .learn(Ab::ARENA_OF_BLOOD, 1),
            Seat::dire(HeroId::AXE).at(offset(MID, -750, 0)),
        ])
        .build();
    let mark = s.checkpoint();
    assert!(s.can_see(dire, mars));
    s.hero(mars).cast_on(Ab::ARENA_OF_BLOOD, aim).until_cast();
    assert_eq!(
        cast_geom(&s, mars, Ab::ARENA_OF_BLOOD),
        (Some(aim), None, Some(Angle::default()), Some(1))
    );
    assert_eq!(
        cast_geom(&s, dire, Ab::ARENA_OF_BLOOD),
        (None, None, Some(Angle::default()), None)
    );
    s.assert_all_replay_parity_since(mark);

    let (mut s, [slardar, axe]) = caster_room(HeroId::SLARDAR);
    let mark = s.checkpoint();
    s.hero(axe).at(offset(MID, 450, 0));
    s.hero(slardar).learn(Ab::CORROSIVE_HAZE, 1);
    let axe_id = s.entity_of(slardar, axe).unwrap();
    s.hero(slardar)
        .cast_on(Ab::CORROSIVE_HAZE, axe)
        .until_cast();
    assert_eq!(
        cast_geom(&s, slardar, Ab::CORROSIVE_HAZE),
        (None, Some(axe_id), Some(Angle::default()), Some(1))
    );
    assert_eq!(
        cast_geom(&s, axe, Ab::CORROSIVE_HAZE),
        (None, None, Some(Angle::default()), None)
    );
    s.assert_all_replay_parity_since(mark);
}

#[test]
fn client_facts_mass_serpent_ward_spawns_and_fog_hiding() {
    let (mut s, [ss, dire]) = caster_room(HeroId::SHADOW_SHAMAN);
    let mark = s.checkpoint();
    let cause = Some(Inflictor::Ability(Ab::MASS_SERPENT_WARD));
    s.hero(ss)
        .learn(Ab::MASS_SERPENT_WARD, 1)
        .cast_on(Ab::MASS_SERPENT_WARD, offset(MID, 300, 0))
        .until_cast();
    let wards = s.wait_summons(ss, Ab::MASS_SERPENT_WARD, 10);
    assert_eq!(wards.len(), 10);
    let caster_id = s.view(ss).id;
    for w in wards {
        let wv = s.unit_view(w);
        assert_eq!(wv.kind, Uk::WardCombat);
        assert!(s.events_for(ss).since(mark).find(|e| matches!(
            e,
            EventKind::UnitSpawned { unit, source, inflictor, at, audience: None, .. }
            if *unit == wv.id && source.as_deref() == Some(&caster_id) && *inflictor == cause && *at == wv.pos
        )).is_some());
    }
    assert!(!has_ev(&s, dire, mark, |e| matches!(
        e,
        EventKind::UnitSpawned {
            kind: Uk::WardCombat,
            ..
        }
    )));
    s.assert_all_replay_parity_since(mark);
}

#[test]
fn client_facts_fogged_death_pose_and_respawn_events() {
    let (mut s, [mars, dire]) = caster_room(HeroId::MARS);
    let mark = s.checkpoint();
    let (m_id, m_pos, m_face) = (s.view(mars).id, s.view(mars).pos, s.view(mars).facing);
    s.hero(mars).suicide();
    assert!(has_ev(&s, mars, mark, |e| matches!(
        e,
        EventKind::Died {
            unit,
            pose: Some(pose),
            audience: None,
            ..
        } if (*unit, pose.at, pose.facing) == (m_id, m_pos, m_face)
    )));
    assert!(has_ev(&s, dire, mark, |e| matches!(
        e,
        EventKind::Died { pose: None, .. }
    )));

    s.hero(mars).respawn();
    let (alive_id, spawn_at) = (s.view(mars).id, s.view(mars).pos);
    assert!(has_ev(&s, mars, mark, |e| matches!(
        e,
        EventKind::UnitRespawned { unit, at, facing, audience: None } if (*unit, *at, *facing) == (alive_id, spawn_at, Angle::default())
    )));
    assert!(!has_ev(&s, dire, mark, |e| matches!(
        e,
        EventKind::UnitRespawned { .. }
    )));
    s.assert_all_replay_parity_since(mark);
}

#[test]
fn client_facts_powershot_flight_and_blink_disjoint() {
    let (mut s, [wr, _]) = caster_room(HeroId::WINDRUNNER);
    s.hero(wr).learn(Ab::POWERSHOT, 1);
    let mark = s.checkpoint();
    s.hero(wr).cast_on(Ab::POWERSHOT, offset(MID, 300, 0));
    let (p_id, from, speed, facing) = wait_ability_proj(&mut s, wr, mark, Ab::POWERSHOT);
    assert_eq!(
        (from, speed, facing),
        (MID, Fixed::from_int(3000), Angle::default())
    );
    s.wait_until(2.s(), "Powershot expires at range 3000", |srv| {
        srv.view_of(wr).projectile(p_id).is_none()
    });
    let end = offset(MID, 3000, 0);
    assert!(has_ev(&s, wr, mark, |e| matches!(
        e,
        EventKind::ProjectileEnded { missile, at, target: None, reason: FlightEnd::Expired, .. }
        if *missile == p_id && *at == end
    )));

    let (mut s, [drow, axe]) = caster_room(HeroId::DROW_RANGER);
    let mark = s.checkpoint();
    s.hero(axe)
        .item(ItemId::BLINK_DAGGER)
        .at(offset(MID, 500, 0));
    let (drow_id, axe_id) = (s.entity_of(axe, drow).unwrap(), s.view(axe).id);
    s.hero(drow).attack(axe);
    let is_shot = |p: &dotaoss_proto::ProjectileView| {
        p.source == Some(drow_id) && p.target == Some(axe_id) && p.inflictor.is_none()
    };
    s.wait_until(2.s(), "Drow arrow in flight", |s| {
        s.view_of(axe).projectiles.iter().any(is_shot)
    });
    let shot_id = s
        .view_of(axe)
        .projectiles
        .iter()
        .find(|p| is_shot(p))
        .unwrap()
        .id;
    let hp_before = s.view(axe).hp;
    let aim = dotaoss_core::point_ahead(s.view(axe).pos, s.view(axe).facing, Fixed::from_int(300));
    s.hero(axe).use_item_on(ItemId::BLINK_DAGGER, aim);
    s.wait_until(1.s(), "Blink disjoints projectile", |s| {
        s.view_of(axe).projectile(shot_id).is_none()
    });
    assert_eq!(s.view(axe).hp, hp_before);
    assert!(has_ev(&s, axe, mark, |e| matches!(
        e,
        EventKind::ProjectileEnded { missile, target: Some(u), reason: FlightEnd::Disjointed, audience: None, .. }
        if (*missile, *u) == (shot_id, axe_id)
    )));
    s.assert_all_replay_parity_since(mark);
}

// =========================================================================
// 3. Forced Motion Validation
// =========================================================================

fn record_forced_for(s: &mut TestServer, dur: Duration, seen: &mut Vec<(Ab, Fp)>) {
    let start = s.game_time();
    while s.game_time() - start < dur {
        s.advance(50.ms());
        for u in s.full_view().units() {
            if let Some(f) = u.forced {
                let ab = match f.inflictor {
                    Some(Inflictor::Ability(ab)) => ab,
                    _ => Ab(0),
                };
                if !seen.contains(&(ab, f.phase)) {
                    seen.push((ab, f.phase));
                }
            }
        }
    }
}

fn record_lifts_for(s: &mut TestServer, dur: Duration) -> Vec<Ef> {
    let (mut lifts, start) = (Vec::new(), s.game_time());
    while s.game_time() - start < dur {
        s.advance(50.ms());
        for u in s.full_view().units() {
            if u.forced.is_some_and(|f| {
                f.phase == Fp::Airborne
                    && u.effects
                        .iter()
                        .any(|e| dotaoss_core::lifts_as_cyclone(e.id))
            }) {
                for e in &u.effects {
                    if !lifts.contains(&e.id) {
                        lifts.push(e.id);
                    }
                }
            }
        }
    }
    lifts
}

fn prep_forced_duel(hero: HeroId) -> (TestServer, [SeatHandle; 2]) {
    TestServer::arena([
        Seat::rad(hero).at(MID).level(25).max_abilities().refresh(),
        Seat::dire(HeroId::AXE)
            .at(offset(MID, 220, 0))
            .level(25)
            .max_abilities(),
    ])
    .preset(RulePreset::SoloMid)
    .with_spectator()
    .build()
}

#[test]
fn forced_motion_5v5_clash_validates_all_sessions() {
    let mid5 = Vec2::from_ints(9200, 9200);
    let heroes = [
        (Team::Radiant, HeroId::MARCI),
        (Team::Radiant, HeroId::EARTHSHAKER),
        (Team::Radiant, HeroId::TINY),
        (Team::Radiant, HeroId::SLARK),
        (Team::Radiant, HeroId::BATRIDER),
        (Team::Dire, HeroId::PUDGE),
        (Team::Dire, HeroId::MAGNATAUR),
        (Team::Dire, HeroId::MONKEY_KING),
        (Team::Dire, HeroId::SNIPER),
        (Team::Dire, HeroId::CRYSTAL_MAIDEN),
    ];
    let specs: Vec<_> = heroes
        .iter()
        .enumerate()
        .map(|(i, &(team, hero))| {
            Seat::new(team, hero)
                .at(offset(
                    mid5,
                    if i < 5 { -250 } else { 250 },
                    (i as i32 % 5) * 90,
                ))
                .level(16)
                .max_abilities()
        })
        .collect();
    let (mut s, seats) = TestServer::builder()
        .no_creeps()
        .with_spectator()
        .seats_vec(specs)
        .build();
    let t0 = s.game_time();
    for seat in seats {
        s.hero(seat).attack(mid5);
    }
    s.advance(2.s());
    assert!(s.game_time() >= t0 + 2.s());
}

#[test]
fn forced_motion_targeted_hero_abilities_and_cyclone_validate() {
    #[derive(Clone, Copy)]
    enum CastT {
        None,
        Enemy,
        Pos(i32, i32),
        VectorEnemy,
    }
    let cases = [
        (HeroId::SLARK, Ab::POUNCE, CastT::None),
        (
            HeroId::CRYSTAL_MAIDEN,
            Ab::CRYSTAL_CLONE,
            CastT::Pos(200, 0),
        ),
        (HeroId::MARCI, Ab::MARCI_DISPOSE, CastT::Enemy),
        (HeroId::MARCI, Ab::MARCI_REBOUND, CastT::VectorEnemy),
        (HeroId::EARTHSHAKER, Ab::ENCHANT_TOTEM, CastT::Pos(350, 0)),
        (HeroId::SNIPER, Ab::CONCUSSIVE_GRENADE, CastT::Pos(200, 0)),
        (HeroId::BATRIDER, Ab::FLAMEBREAK, CastT::Pos(220, 0)),
        (HeroId::BEASTMASTER, Ab::PRIMAL_ROAR, CastT::Enemy),
        (HeroId::ENCHANTRESS, Ab::BUNNY_HOP, CastT::None),
        (HeroId::RINGMASTER, Ab::WHEEL_OF_WONDER, CastT::Pos(300, 0)),
        (HeroId::LARGO, Ab::CATCHY_LICK, CastT::Enemy),
        (HeroId::TINY, Ab::TINY_TOSS, CastT::Enemy),
        (HeroId::PUDGE, Ab::MEAT_HOOK, CastT::Pos(220, 0)),
        (HeroId::LION, Ab::EARTH_SPIKE, CastT::Enemy),
        (HeroId::NYX_ASSASSIN, Ab::NYX_IMPALE, CastT::Pos(220, 0)),
        (HeroId::MAGNATAUR, Ab::SKEWER, CastT::Pos(400, 0)),
        (HeroId::SNAPFIRE, Ab::FIRESNAP_COOKIE, CastT::Enemy),
    ];
    let mut seen = Vec::new();
    for (hero, ab, kind) in cases {
        let (mut s, [c, d]) = prep_forced_duel(hero);
        if matches!(
            ab,
            Ab::CONCUSSIVE_GRENADE | Ab::CRYSTAL_CLONE | Ab::BUNNY_HOP
        ) {
            s.hero(c).shard();
        }
        if ab == Ab::ENCHANT_TOTEM {
            s.hero(c).scepter();
        }
        s.hero(c).refresh();
        let (slot, d_id) = (s.view(c).ability_slot(ab), s.entity_of(c, d).unwrap());
        let target = match kind {
            CastT::None => Target::None,
            CastT::Enemy => Target::Unit(d_id),
            CastT::Pos(dx, dy) => Target::Pos(offset(MID, dx, dy)),
            CastT::VectorEnemy => Target::VectorUnit {
                unit: d_id,
                end: offset(MID, 600, 0),
            },
        };
        s.hero(c)
            .try_order(Order::Cast { slot, target })
            .allow_rejected();
        record_forced_for(&mut s, 1.5.s(), &mut seen);
    }
    let (mut s, [lion, axe]) = prep_forced_duel(HeroId::LION);
    s.hero(lion)
        .item(ItemId::CYCLONE)
        .use_item_on(ItemId::CYCLONE, axe);
    record_forced_for(&mut s, 1.s(), &mut seen);
    for ab in [
        Ab(0),
        Ab::POUNCE,
        Ab::CRYSTAL_CLONE,
        Ab::MARCI_DISPOSE,
        Ab::ENCHANT_TOTEM,
        Ab::FLAMEBREAK,
        Ab::BUNNY_HOP,
        Ab::CATCHY_LICK,
    ] {
        assert!(
            seen.contains(&(ab, Fp::Airborne)),
            "missing {ab:?} in {seen:?}"
        );
    }
}

type ForcedCast = fn(&mut TestServer, SeatHandle, SeatHandle);

#[test]
fn forced_motion_mk_shard_huskar_tusk_mars_and_snapfire_validate() {
    let mut seen = Vec::new();
    let cases: [(HeroId, Duration, ForcedCast); 5] = [
        (HeroId::MONKEY_KING, 1.2.s(), |s, c, _| {
            s.hero(c)
                .shard()
                .toggle_auto(Ab::BOUNDLESS_STRIKE)
                .cast_on(Ab::BOUNDLESS_STRIKE, offset(MID, 400, 0));
        }),
        (HeroId::HUSKAR, 1.5.s(), |s, c, _| {
            s.hero(c).cast(Ab::INNER_FIRE);
        }),
        (HeroId::TUSK, 1.5.s(), |s, c, d| {
            s.hero(c).scepter().refresh().cast_on(Ab::WALRUS_KICK, d);
        }),
        (HeroId::MARS, 1.5.s(), |s, c, d| {
            s.hero(d).at(offset(MID, 490, 120));
            s.hero(c).cast_on(Ab::ARENA_OF_BLOOD, MID);
        }),
        (HeroId::SNAPFIRE, 1.5.s(), |s, c, _| {
            s.hero(c)
                .level(30)
                .max_abilities()
                .talent(TalentSlot::of::<4>())
                .refresh()
                .cast_on(Ab::SCATTERBLAST, offset(MID, 650, 0));
        }),
    ];
    for (hero, dur, cast) in cases {
        let (mut s, [c, d]) = prep_forced_duel(hero);
        cast(&mut s, c, d);
        record_forced_for(&mut s, dur, &mut seen);
    }
    for ab in [
        Ab::BOUNDLESS_STRIKE,
        Ab::INNER_FIRE,
        Ab::WALRUS_KICK,
        Ab::ARENA_OF_BLOOD,
        Ab::SCATTERBLAST,
    ] {
        assert!(seen.contains(&(ab, Fp::Airborne)), "missing {ab:?}");
    }
    for ab in [Ab::POUNCE, Ab::CRYSTAL_CLONE, Ab::FLAMEBREAK, Ab::BUNNY_HOP] {
        assert!(
            dotaoss_core::forced_movement_bounds(ab, Fp::Airborne, false)
                .is_some_and(|bounds| !bounds.needs_stun),
            "{ab:?} must allow unstunned Airborne ForcedView"
        );
    }
    for ab in [Ab::DEPLOY_TURRETS, Ab::TREE_DANCE, Ab::PRIMAL_SPRING] {
        assert!(
            dotaoss_core::forced_movement_bounds(ab, Fp::Airborne, false)
                .is_some_and(|bounds| bounds.needs_stun),
            "{ab:?} must require STUNNED for Airborne ForcedView"
        );
    }
    assert_eq!(dotaoss_core::MARCI_FORCED_HEIGHT, 250);
}

fn split_brewling(ab: Ab) -> (TestServer, SeatHandle, UnitHandle) {
    let (mut s, [brew, axe]) = prep_forced_duel(HeroId::BREWMASTER);
    s.hero(brew).cast(Ab::PRIMAL_SPLIT);
    let spirit = s.wait_spawn(brew, "brewling", |u| u.abilities.iter().any(|a| a.id == ab));
    (s, axe, spirit)
}

#[test]
fn forced_motion_brewmaster_spirits_and_invoker_tornado_validate() {
    let (mut s, axe, fire) = split_brewling(Ab::CINDER_DASH);
    s.unit(fire).cast_on(Ab::CINDER_DASH, axe);
    let mut b_seen = Vec::new();
    record_forced_for(&mut s, 1.5.s(), &mut b_seen);
    assert!(b_seen.contains(&(Ab::CINDER_DASH, Fp::Airborne)));

    let (mut s, axe, storm) = split_brewling(Ab::STORM_CYCLONE);
    s.unit(storm).cast_on(Ab::STORM_CYCLONE, axe);
    assert!(record_lifts_for(&mut s, 1.5.s()).contains(&Ef::STORM_CYCLONE));
}

#[test]
fn forced_motion_invoker_tornado_validates() {
    let (mut s, [inv, _]) = prep_forced_duel(HeroId::INVOKER);
    for slot in [
        AbilitySlot::of::<1>(),
        AbilitySlot::of::<1>(),
        AbilitySlot::of::<0>(),
        AbilitySlot::of::<5>(),
    ] {
        s.hero(inv).order(Order::Cast {
            slot,
            target: Target::None,
        });
    }
    assert_eq!(s.view(inv).abilities[3].id, Ab::TORNADO);
    s.hero(inv).cast_on(Ab::TORNADO, offset(MID, 220, 0));
    assert!(record_lifts_for(&mut s, 1.5.s()).contains(&Ef::INVOKER_TORNADO));
}

// =========================================================================
// 4. Objective Readiness & Click Legality Parity
// =========================================================================

fn has_ev(
    s: &TestServer,
    seat: SeatHandle,
    mark: Checkpoint,
    pred: impl Fn(&EventKind) -> bool,
) -> bool {
    s.events_for(seat).since(mark).find(pred).is_some()
}

fn obj_room(
    kind: ObjectiveKind,
    spectator: bool,
    seats: [Seat; 2],
) -> (TestServer, [SeatHandle; 2]) {
    let mut b = TestServer::builder()
        .no_creeps()
        .rule(move |r| r.objectives = ObjectiveSet::of(kind))
        .with_replay_parity();
    if spectator {
        b = b.with_spectator();
    }
    b.seats(seats).build()
}

fn obj_near(s: &TestServer, seat: SeatHandle, kind: Uk, pos: Vec2) -> UnitHandle {
    s.require_unit(seat, |u| {
        u.kind == kind && u.pos.within(pos, Fixed::from_int(64))
    })
}

fn obj_readiness(
    s: &TestServer,
    seat: SeatHandle,
    kind: Uk,
    pos: Vec2,
) -> Option<ObjectiveReadiness> {
    s.view_of(seat)
        .units()
        .find(|u| u.kind == kind && u.pos.within(pos, Fixed::from_int(64)))
        .unwrap()
        .objective_ready
}

fn wait_obj(
    s: &mut TestServer,
    seat: SeatHandle,
    kind: Uk,
    pos: Vec2,
    want: Option<ObjectiveReadiness>,
    timeout: Duration,
) {
    s.wait_until(timeout, "objective readiness transitions", |srv| {
        obj_readiness(srv, seat, kind, pos) == want
    });
}

fn assert_obj_pair(
    s: &TestServer,
    rad: SeatHandle,
    dire: SeatHandle,
    kind: Uk,
    pos: Vec2,
    want_r: Option<ObjectiveReadiness>,
    want_d: Option<ObjectiveReadiness>,
) {
    assert_eq!(
        (
            obj_readiness(s, rad, kind, pos),
            obj_readiness(s, dire, kind, pos)
        ),
        (want_r, want_d)
    );
}

#[test]
fn objective_readiness_shrine_of_wisdom_and_fog_replay() {
    let pos = map_of(DOTA_ID).shrines[0];
    let (mut s, [rad, dire]) = obj_room(
        ObjectiveKind::Shrines,
        true,
        [
            Seat::rad(HeroId::AXE).at(offset(pos, 500, 0)),
            Seat::dire(HeroId::CRYSTAL_MAIDEN),
        ],
    );
    let mark = s.checkpoint();
    assert_eq!(s.view(rad).objective_ready, None);
    assert_obj_pair(&s, rad, dire, Uk::Shrine, pos, LOCKED, None);

    s.set_game_time(419);
    wait_obj(&mut s, rad, Uk::Shrine, pos, BOTH_READY, 3.s());
    assert_eq!(obj_readiness(&s, dire, Uk::Shrine, pos), None);
    let spec_ready = s
        .full_view()
        .units()
        .find(|u| u.kind == Uk::Shrine && u.pos.within(pos, Fixed::from_int(64)))
        .unwrap()
        .objective_ready;
    assert_eq!(spec_ready, BOTH_READY);
    s.hero(rad).at(offset(pos, 120, 0));
    wait_obj(&mut s, rad, Uk::Shrine, pos, LOCKED, 5.s());
    assert_eq!(obj_readiness(&s, dire, Uk::Shrine, pos), None);
    s.assert_all_replay_parity_since(mark);
}

#[test]
fn objective_readiness_outpost_guard_t2_unlock_and_capture_replay() {
    let pos = map_of(DOTA_ID)
        .outposts
        .iter()
        .find(|o| o.home == Team::Radiant)
        .unwrap()
        .at;
    let (mut s, [rad, dire]) = obj_room(
        ObjectiveKind::Outposts,
        false,
        [Seat::rad(HeroId::AXE), Seat::dire(HeroId::CRYSTAL_MAIDEN)],
    );
    let mark = s.checkpoint();
    assert_obj_pair(&s, rad, dire, Uk::Outpost, pos, LOCKED, LOCKED);
    s.start_game();
    assert_eq!(obj_readiness(&s, rad, Uk::Outpost, pos), LOCKED);

    let t2_lane = map_of(DOTA_ID)
        .radiant_towers
        .iter()
        .find(|(_, tier, _)| *tier == 2)
        .unwrap()
        .0;
    let t2 = s.tower(rad, Team::Radiant, t2_lane, 2);
    s.hero(rad).destroy(t2);
    wait_obj(&mut s, dire, Uk::Outpost, pos, DIRE_READY, 1.s());
    assert_eq!(obj_readiness(&s, rad, Uk::Outpost, pos), DIRE_READY);

    s.hero(dire).at(offset(pos, 120, 0));
    let op = obj_near(&s, dire, Uk::Outpost, pos);
    s.hero(dire).attack(op);
    wait_obj(&mut s, rad, Uk::Outpost, pos, RAD_READY, 8.s());
    assert_eq!(obj_readiness(&s, dire, Uk::Outpost, pos), RAD_READY);
    s.assert_all_replay_parity_since(mark);
}

#[test]
fn objective_readiness_watcher_fog_lighting_and_lamp_off_replay() {
    let pos = map_of(DOTA_ID).watchers[9];
    let (mut s, [rad, dire]) = obj_room(
        ObjectiveKind::Watchers,
        false,
        [
            Seat::rad(HeroId::AXE).at(offset(pos, 120, 0)),
            Seat::dire(HeroId::CRYSTAL_MAIDEN),
        ],
    );
    let mark = s.checkpoint();
    assert_obj_pair(&s, rad, dire, Uk::Watcher, pos, LOCKED, None);
    s.start_game();
    assert_obj_pair(&s, rad, dire, Uk::Watcher, pos, BOTH_READY, BOTH_READY);

    let rad_w = obj_near(&s, rad, Uk::Watcher, pos);
    s.hero(rad).attack(rad_w);
    wait_obj(&mut s, rad, Uk::Watcher, pos, DIRE_READY, 3.s());
    assert_eq!(obj_readiness(&s, dire, Uk::Watcher, pos), BOTH_READY);
    s.hero(dire).at(offset(pos, -120, 0));
    assert_eq!(obj_readiness(&s, dire, Uk::Watcher, pos), DIRE_READY);
    let dire_w = obj_near(&s, dire, Uk::Watcher, pos);
    s.hero(dire).attack(dire_w);
    wait_obj(&mut s, dire, Uk::Watcher, pos, LOCKED, 3.s());
    assert_eq!(obj_readiness(&s, rad, Uk::Watcher, pos), LOCKED);
    s.assert_all_replay_parity_since(mark);
}

#[test]
fn objective_readiness_twin_gate_and_fiends_gate_replay() {
    let gate_pos = map_of(DOTA_ID).twin_gates[0].at;
    let (mut s, [ul, dire]) = obj_room(
        ObjectiveKind::TwinGates,
        false,
        [
            Seat::rad(HeroId::ABYSSAL_UNDERLORD)
                .at(Vec2::from_ints(7000, 7000))
                .level(7)
                .learn(Ab::DARK_PORTAL, 1),
            Seat::dire(HeroId::AXE),
        ],
    );
    let mark = s.checkpoint();
    for seat in [ul, dire] {
        assert_eq!(obj_readiness(&s, seat, Uk::TwinGate, gate_pos), BOTH_READY);
    }
    s.all_vision(true);
    s.hero(ul)
        .cast_on(Ab::DARK_PORTAL, Vec2::from_ints(9500, 9500))
        .until_cast();
    let _ = s.wait_spawn(ul, "Fiend's Gate", |u| {
        u.kind == Uk::TwinGate && u.team == Team::Radiant
    });
    for seat in [ul, dire] {
        let ready = s
            .view_of(seat)
            .units()
            .find(|u| u.kind == Uk::TwinGate && u.team == Team::Radiant)
            .unwrap()
            .objective_ready;
        assert_eq!(ready, RAD_READY);
    }
    s.assert_all_replay_parity_since(mark);
}

fn assert_clicks_as(
    s: &TestServer,
    seat: SeatHandle,
    unit: Option<EntityId>,
    tgt: EntityId,
    want: Verdict,
) {
    for order in [
        Order::Attack {
            target: dotaoss_proto::AttackTarget::Unit(tgt),
        },
        Order::Move {
            target: dotaoss_proto::NavTarget::Unit(tgt),
        },
    ] {
        assert_eq!(
            s.assert_exact_parity(seat, unit, order, dotaoss_proto::QueueMode::Now),
            want,
            "{order:?}"
        );
    }
}

fn assert_legal(s: &TestServer, seat: SeatHandle, tgt: EntityId) {
    assert_clicks_as(s, seat, None, tgt, Verdict::Legal);
}

fn assert_disabled(s: &TestServer, seat: SeatHandle, tgt: EntityId) {
    assert_clicks_as(s, seat, None, tgt, Verdict::Illegal(Rj::Disabled));
}

fn assert_clicks_root_unknown(s: &TestServer, seat: SeatHandle, tgt: EntityId) {
    for order in [
        Order::Attack {
            target: dotaoss_proto::AttackTarget::Unit(tgt),
        },
        Order::Move {
            target: dotaoss_proto::NavTarget::Unit(tgt),
        },
    ] {
        assert_eq!(
            s.assert_order_parity(seat, None, order),
            Verdict::Unknown(UnknownReason::RootState)
        );
    }
}

fn dream_coil_leash(s: &mut TestServer, puck: SeatHandle, victim: SeatHandle, gate: EntityId) {
    let spot = s.view(victim).pos;
    s.hero(puck).cast_on(Ab::DREAM_COIL, spot);
    s.wait_until(3.s(), "Dream Coil leashes without stun", |srv| {
        for order in [
            Order::Attack {
                target: dotaoss_proto::AttackTarget::Unit(gate),
            },
            Order::Move {
                target: dotaoss_proto::NavTarget::Unit(gate),
            },
        ] {
            assert_ne!(
                srv.assert_order_parity(victim, None, order),
                Verdict::Unknown(UnknownReason::MalformedView)
            );
        }
        let u = srv.view(victim);
        u.has_effect(Ef::DREAM_COIL) && !u.is_stunned()
    });
}

fn click_seat(team: Team, hero: HeroId, at: Vec2) -> Seat {
    Seat::new(team, hero).at(at).level(18).max_abilities()
}

fn click_arena<const N: usize>(seats: [Seat; N]) -> (TestServer, [SeatHandle; N]) {
    let (mut s, h) = TestServer::builder().no_creeps().seats(seats).build();
    s.start_game();
    (s, h)
}

#[test]
fn objectives_click_legality_parity_watcher() {
    let wat = map_of(DOTA_ID).watchers[4];
    let (mut s, [rad, dire]) = click_arena([
        click_seat(Team::Radiant, HeroId::SVEN, offset(wat, 120, 0)),
        click_seat(Team::Dire, HeroId::PUCK, offset(wat, -120, 0)),
    ]);
    for seat in [rad, dire] {
        s.hero(seat).invulnerable(true);
    }
    let w_rad = s.require_unit(rad, |u| u.kind == Uk::Watcher && u.pos == wat);
    let w_rad_id = s.unit_view(w_rad).id;
    assert_legal(&s, rad, w_rad_id);
    s.hero(rad).attack(w_rad);
    s.wait_until(3.s(), "Watcher lit", |s| {
        s.unit_view(w_rad).lit_for == Some(Team::Radiant)
    });
    assert_legal(&s, rad, w_rad_id);
    s.hero(rad).attack(w_rad);
    s.advance(1.2.s());
    s.expect_no_status(rad, Sf::CHANNELLING);

    let w_dire = s.require_unit(dire, |u| u.kind == Uk::Watcher && u.pos == wat);
    let w_dire_id = s.unit_view(w_dire).id;
    assert_legal(&s, dire, w_dire_id);
    s.hero(dire).attack(w_dire);
    s.wait_until(3.s(), "Watcher put out", |s| {
        let u = s.unit_view(w_dire);
        u.lit_for.is_none() && u.has_effect(Ef::LAMP_OFF)
    });
    assert_legal(&s, rad, w_rad_id);
    assert_legal(&s, dire, w_dire_id);
    // A click made in a stun waits for its end; a hexed hero is refused it.
    for ctrl in [Ck::Silence, Ck::Root, Ck::Stun] {
        s.hero(rad).control(rad, ctrl, 3.s());
        assert_legal(&s, rad, w_rad_id);
    }
    s.hero(rad).control(rad, Ck::Hex, 2.s());
    assert_disabled(&s, rad, w_rad_id);
}

#[test]
fn objectives_click_legality_parity_outpost() {
    let pos = map_of(DOTA_ID).outposts[0].at;
    let (mut s, [rad, dire]) = click_arena([
        Seat::rad(HeroId::SVEN)
            .at(offset(pos, -150, -150))
            .level(18),
        Seat::dire(HeroId::PUCK).at(offset(pos, 150, 150)).level(18),
    ]);
    for seat in [rad, dire] {
        s.hero(seat).invulnerable(true);
    }
    let op_d = s.require_unit(dire, |u| u.kind == Uk::Outpost && u.pos == pos);
    let op_r = s.require_unit(rad, |u| u.kind == Uk::Outpost && u.pos == pos);
    let (op_d_id, op_r_id) = (s.unit_view(op_d).id, s.unit_view(op_r).id);
    s.expect_effect(op_d, Ef::CAPTURE_GUARD);
    assert_legal(&s, dire, op_d_id);
    s.hero(dire).attack(op_d);
    s.advance(2.s());
    assert_eq!(s.unit_view(op_d).team, Team::Radiant);

    let t2 = s.tower(dire, Team::Radiant, rules::LANE_MID, 2);
    s.hero(dire).destroy(t2);
    s.wait_effect_end(op_d, Ef::CAPTURE_GUARD);
    assert_legal(&s, dire, op_d_id);
    s.hero(dire).attack(op_d);
    s.wait_until(8.s(), "Dire captures Outpost", |s| {
        s.unit_view(op_d).team == Team::Dire
    });
    assert_legal(&s, dire, op_d_id);
    assert_legal(&s, rad, op_r_id);
    // A click made in a stun waits for its end; a hexed hero is refused it.
    s.hero(rad).stun(rad, 2.s());
    assert_legal(&s, rad, op_r_id);
    s.hero(rad).control(rad, Ck::Hex, 2.s());
    assert_disabled(&s, rad, op_r_id);
    assert_legal(&s, dire, op_d_id);
}

#[test]
fn objectives_click_legality_parity_twin_gate() {
    let gate_from = DOTA_TWIN_GATES[1].at;
    let (mut s, [rad, puck]) = click_arena([
        click_seat(Team::Radiant, HeroId::SVEN, offset(gate_from, 0, -170))
            .item("item_black_king_bar"),
        click_seat(Team::Dire, HeroId::PUCK, offset(gate_from, 300, -170)),
    ]);
    let gate = s.require_unit(rad, |u| u.kind == Uk::TwinGate && u.pos == gate_from);
    let gate_id = s.unit_view(gate).id;
    assert_legal(&s, rad, gate_id);
    s.hero(rad).set_pools(100, 0);
    assert_clicks_as(&s, rad, None, gate_id, Verdict::Illegal(Rj::NotEnoughMana));
    s.hero(rad)
        .refresh_hero(true, true)
        .control(rad, Ck::Silence, 3.s());
    assert_legal(&s, rad, gate_id);
    s.hero(rad).control(rad, Ck::Root, 3.s());
    assert_disabled(&s, rad, gate_id);
    s.hero(rad).stun(rad, 1.s());
    assert_disabled(&s, rad, gate_id);
    s.hero(rad).clear_modifiers(rad);

    dream_coil_leash(&mut s, puck, rad, gate_id);
    assert_disabled(&s, rad, gate_id);
    s.hero(rad).use_item("item_black_king_bar");
    s.expect_status(rad, Sf::MAGIC_IMMUNE);
    s.expect_effect(rad, Ef::DREAM_COIL);
    assert_clicks_root_unknown(&s, rad, gate_id);

    s.hero(rad)
        .clear_modifiers(rad)
        .refresh_hero(true, true)
        .attack(gate);
    s.wait_within(rad, DOTA_TWIN_GATES[0].exit, 200);
}

#[test]
fn objectives_click_legality_parity_fiends_gate() {
    let mid_fg = Vec2::from_ints(9200, 9200);
    let (mut s, [ul, ally, foe]) = click_arena([
        click_seat(Team::Radiant, HeroId::ABYSSAL_UNDERLORD, mid_fg),
        click_seat(Team::Radiant, HeroId::SVEN, offset(mid_fg, 300, 0)).item("item_black_king_bar"),
        click_seat(Team::Dire, HeroId::PUCK, offset(mid_fg, 600, 0)),
    ]);
    s.hero(ul).cast(Ab::DARK_PORTAL).until_cast();
    let rad_gates = |srv: &TestServer, seat| -> Vec<EntityId> {
        srv.find_units(seat, |u| u.kind == Uk::TwinGate && u.team == Team::Radiant)
            .into_iter()
            .map(|h| srv.unit_view(h).id)
            .collect()
    };
    s.wait_until(3.s(), "Fiend's Gate pair opens", |srv| {
        rad_gates(srv, ally).len() == 2
    });
    let ally_gates = rad_gates(&s, ally);
    assert_legal(&s, ally, ally_gates[0]);
    s.hero(ally).set_pools(100, 0);
    assert_legal(&s, ally, ally_gates[0]);
    s.hero(ally).control(ally, Ck::Silence, 3.s());
    assert_legal(&s, ally, ally_gates[0]);
    s.hero(ally).control(ally, Ck::Root, 3.s());
    assert_disabled(&s, ally, ally_gates[0]);
    s.hero(ally).stun(ally, 1.s());
    assert_disabled(&s, ally, ally_gates[1]);
    s.hero(ally).clear_modifiers(ally).refresh_hero(true, true);

    dream_coil_leash(&mut s, foe, ally, ally_gates[0]);
    assert_disabled(&s, ally, ally_gates[0]);
    s.hero(ally).use_item("item_black_king_bar");
    for &g in &ally_gates {
        assert_clicks_root_unknown(&s, ally, g);
    }

    let cour = s.courier_unit(ally);
    let cour_id = s.unit_view(cour).id;
    assert_clicks_as(&s, ally, Some(cour_id), ally_gates[0], Verdict::Legal);
    s.hero(ally).control(cour, Ck::Root, 3.s());
    assert_clicks_as(&s, ally, Some(cour_id), ally_gates[0], Verdict::Legal);

    // Opposing viewer sees only the sighted Fiend's Gate endpoint, not the fogged far end.
    let foe_gates = rad_gates(&s, foe);
    assert_eq!(foe_gates.len(), 1);
    s.hero(foe).set_pools(100, 0).control(foe, Ck::Root, 3.s());
    assert_legal(&s, foe, foe_gates[0]);
    s.hero(foe).stun(foe, 1.s());
    assert_legal(&s, foe, foe_gates[0]);

    let ul_gate = s.require_unit(ul, |u| u.kind == Uk::TwinGate && u.team == Team::Radiant);
    s.hero(ul).destroy(ul_gate);
    for seat in [ul, ally, foe] {
        assert!(rad_gates(&s, seat).is_empty());
    }
}

// =========================================================================
// 5. Position Discontinuities (Blinks, TP, Swap, Glimpse, Fog, Dashes)
// =========================================================================

type JumpTold = (Option<Vec2>, Option<Vec2>, Rc, Option<Inflictor>);

fn jumps_since(
    s: &TestServer,
    seat: SeatHandle,
    mark: dotaoss_testkit::Checkpoint,
) -> Vec<(EntityId, JumpTold)> {
    s.events_for(seat)
        .since(mark)
        .all()
        .filter_map(|ev| match ev.kind {
            EventKind::PositionDiscontinuity {
                entity,
                from,
                to,
                cause,
                inflictor,
            } => Some((entity, (from, to, cause, inflictor))),
            _ => None,
        })
        .collect()
}

fn wait_jump_since(s: &mut TestServer, seat: SeatHandle, mark: dotaoss_testkit::Checkpoint) {
    s.wait_until(4.s(), "PositionDiscontinuity emitted", |s| {
        !jumps_since(s, seat, mark).is_empty()
    });
}

fn jumps_for(s: &TestServer, seat: SeatHandle) -> Vec<(EntityId, JumpTold)> {
    s.events_for(seat)
        .all()
        .filter_map(|ev| match ev.kind {
            EventKind::PositionDiscontinuity {
                entity,
                from,
                to,
                cause,
                inflictor,
            } => Some((entity, (from, to, cause, inflictor))),
            _ => None,
        })
        .collect()
}

fn wait_jump(s: &mut TestServer, seat: SeatHandle) {
    s.wait_until(4.s(), "PositionDiscontinuity emitted", |s| {
        !jumps_for(s, seat).is_empty()
    });
}

fn jump_duel(
    heroes: [HeroId; 2],
    apart: i32,
    all_vision: bool,
    replay: bool,
) -> (TestServer, [SeatHandle; 2]) {
    let mut b = TestServer::arena([
        Seat::rad(heroes[0]).at(MID).level(18).max_abilities(),
        Seat::dire(heroes[1])
            .at(offset(MID, apart * 7 / 10, apart * 7 / 10))
            .level(18)
            .max_abilities(),
    ])
    .preset(RulePreset::SoloMid)
    .all_vision(all_vision)
    .day();
    if replay {
        b = b.with_replay_parity();
    }
    let (mut s, seats) = b.build();
    s.clear_events();
    (s, seats)
}

const DAGGER_INF: Option<Inflictor> = Some(Inflictor::Item(ItemId::BLINK_DAGGER));

#[test]
fn position_jumps_blink_dagger_and_ability_blinks() {
    let (mut s, [own, _]) = jump_duel([HeroId::PUDGE, HeroId::AXE], 4000, true, false);
    s.hero(own).item(ItemId::BLINK_DAGGER);
    s.clear_events();
    let from = s.view(own).pos;
    s.hero(own)
        .use_item_on(ItemId::BLINK_DAGGER, offset(from, 0, 900));
    wait_jump(&mut s, own);
    let landed = s.view(own).pos;
    assert_eq!(
        jumps_for(&s, own),
        [(
            s.view(own).id,
            (Some(from), Some(landed), Rc::Blink, DAGGER_INF)
        )]
    );
    s.events_for(own)
        .item_uses()
        .item(ItemId::BLINK_DAGGER)
        .assert_any();

    s.hero(own).refresh();
    s.clear_events();
    let sf = s.view(own).pos;
    s.hero(own)
        .use_item_on(ItemId::BLINK_DAGGER, offset(sf, 40, 0));
    wait_jump(&mut s, own);
    let sl = s.view(own).pos;
    assert_ne!(sl, sf);
    assert_eq!(
        jumps_for(&s, own)[0].1,
        (Some(sf), Some(sl), Rc::Blink, DAGGER_INF)
    );

    for (hero, ab, ahead) in [
        (HeroId::ANTIMAGE, Ab::ANTIMAGE_BLINK, 700),
        (HeroId::PUCK, Ab::WANING_RIFT, 80),
        (HeroId::SAND_KING, Ab::BURROWSTRIKE, 350),
    ] {
        let (mut s, [c, _]) = jump_duel([hero, HeroId::AXE], 4000, true, false);
        let f = s.view(c).pos;
        s.hero(c)
            .cast_on(ab, offset(f, ahead * 7 / 10, ahead * 7 / 10));
        wait_jump(&mut s, c);
        let l = s.view(c).pos;
        assert_ne!(l, f);
        assert_eq!(
            jumps_for(&s, c)[0].1,
            (Some(f), Some(l), Rc::Blink, Some(Inflictor::Ability(ab)))
        );
    }

    let (mut s, [pa, axe]) = jump_duel([HeroId::PHANTOM_ASSASSIN, HeroId::AXE], 900, true, false);
    s.hero(pa).cast_on(Ab::PHANTOM_STRIKE, axe);
    wait_jump(&mut s, pa);
    let pa_l = s.view(pa).pos;
    let pa_j: Vec<_> = jumps_for(&s, pa)
        .into_iter()
        .filter(|(e, _)| *e == s.view(pa).id)
        .collect();
    assert_eq!(pa_j.len(), 1);
    assert_eq!(
        (pa_j[0].1.1, pa_j[0].1.2, pa_j[0].1.3),
        (
            Some(pa_l),
            Rc::Blink,
            Some(Inflictor::Ability(Ab::PHANTOM_STRIKE))
        )
    );
}

#[test]
fn position_jumps_tp_scroll_and_cheat_placed() {
    let (mut s, [pudge, _]) = jump_duel([HeroId::PUDGE, HeroId::AXE], 4000, true, false);
    let from = s.view(pudge).pos;
    s.hero(pudge).item(ItemId::TOWN_PORTAL_SCROLL).refresh();
    s.clear_events();
    let tp_use = Order::Use {
        slot: ItemSlot::TOWN_PORTAL,
        target: Target::None,
    };
    s.hero(pudge).order(tp_use);
    s.wait_until(1.s(), "TP channel starts", |s| {
        !s.view_of(pudge).teleports.is_empty()
    });
    let dest = s.view_of(pudge).teleports[0].destination;
    assert!(jumps_for(&s, pudge).is_empty());
    wait_jump(&mut s, pudge);
    let landed = s.view(pudge).pos;
    assert_eq!(landed, dest);
    assert_eq!(
        jumps_for(&s, pudge)[0].1,
        (
            Some(from),
            Some(landed),
            Rc::Teleport,
            Some(Inflictor::Item(ItemId::TOWN_PORTAL_SCROLL))
        )
    );

    let (mut s, [p, _]) = jump_duel([HeroId::PUDGE, HeroId::AXE], 4000, true, false);
    let pl_from = s.view(p).pos;
    s.hero(p).at(offset(MID, 0, 1200));
    let pl_j = jumps_for(&s, p);
    assert_eq!(pl_j.len(), 1);
    assert_eq!(
        (pl_j[0].1.0, pl_j[0].1.2, pl_j[0].1.3),
        (Some(pl_from), Rc::Placed, None)
    );
}

#[test]
fn position_jumps_nether_swap_and_glimpse() {
    let (mut s, [vs, axe]) = jump_duel([HeroId::VENGEFUL_SPIRIT, HeroId::AXE], 700, true, false);
    s.hero(vs).cast_on(Ab::NETHER_SWAP, axe);
    wait_jump(&mut s, vs);
    let sw = jumps_for(&s, vs);
    assert_eq!(sw.len(), 2);
    assert_eq!((sw[0].1.1, sw[1].1.1), (sw[1].1.0, sw[0].1.0));
    for (_, j) in &sw {
        assert_eq!(
            (j.2, j.3),
            (Rc::Swap, Some(Inflictor::Ability(Ab::NETHER_SWAP)))
        );
    }

    let (mut s, [dis, axe]) = jump_duel([HeroId::DISRUPTOR, HeroId::AXE], 600, true, false);
    s.hero(axe).move_to(offset(MID, 1500, 0));
    s.advance(3.3.s());
    s.clear_events();
    s.hero(dis).cast_on(Ab::GLIMPSE, axe);
    wait_jump(&mut s, dis);
    let gl_j = jumps_for(&s, dis);
    assert_eq!(gl_j.len(), 1);
    assert_eq!(
        (gl_j[0].1.2, gl_j[0].1.3),
        (Rc::Forced, Some(Inflictor::Ability(Ab::GLIMPSE)))
    );
    assert_eq!(jumps_for(&s, axe)[0].1, gl_j[0].1);
}

#[test]
fn position_jumps_fog_redaction_and_replay_parity() {
    let (mut s, [p, a]) = jump_duel([HeroId::PUDGE, HeroId::AXE], 1400, false, true);
    let mark = s.checkpoint();
    s.hero(p).item(ItemId::BLINK_DAGGER);
    let blink_out = s.checkpoint();
    let start = s.view(p).pos;
    assert!(s.can_see(a, p));
    s.hero(p)
        .use_item_on(ItemId::BLINK_DAGGER, offset(start, -850, -850));
    wait_jump_since(&mut s, p, blink_out);
    assert!(!s.can_see(a, p));
    assert_eq!(
        jumps_since(&s, a, blink_out)[0].1,
        (Some(start), None, Rc::Blink, DAGGER_INF)
    );

    let blink_in = s.checkpoint();
    s.hero(p).refresh().use_item_on(ItemId::BLINK_DAGGER, start);
    wait_jump_since(&mut s, a, blink_in);
    let arrived = s.view(p).pos;
    assert_eq!(
        jumps_since(&s, a, blink_in)[0].1,
        (None, Some(arrived), Rc::Blink, DAGGER_INF)
    );
    s.assert_all_replay_parity_since(mark);

    let (mut s, [p, a]) = jump_duel([HeroId::PUDGE, HeroId::AXE], 6000, false, true);
    let mark = s.checkpoint();
    s.hero(p).item(ItemId::BLINK_DAGGER);
    let fog_blink = s.checkpoint();
    let start = s.view(p).pos;
    assert!(!s.can_see(a, p));
    s.hero(p)
        .use_item_on(ItemId::BLINK_DAGGER, offset(start, 0, 1000));
    wait_jump_since(&mut s, p, fog_blink);
    assert_eq!(jumps_since(&s, p, fog_blink).len(), 1);
    assert!(jumps_since(&s, a, fog_blink).is_empty());
    s.assert_all_replay_parity_since(mark);
}

#[test]
fn position_jumps_zero_for_walking_and_force_staff() {
    let (mut s, [p, a]) = jump_duel([HeroId::PUDGE, HeroId::AXE], 4000, true, false);
    let w_start = s.view(p).pos;
    s.hero(p).move_to(offset(w_start, 0, -1500));
    s.advance(4.s());
    assert!(!s.view(p).pos.within(w_start, Fixed::from_int(800)));

    s.hero(a).item(ItemId::FORCE_STAFF);
    let fs_before = s.view(a).pos;
    s.hero(a).use_item_on(ItemId::FORCE_STAFF, a);
    s.advance(1.4.s());
    assert!(!s.view(a).pos.within(fs_before, Fixed::from_int(400)));
    assert!(jumps_for(&s, p).is_empty() && jumps_for(&s, a).is_empty());
}

#[test]
fn position_jumps_zero_for_ten_hero_dashes_charges_and_leaps() {
    #[derive(Clone, Copy)]
    enum DashAim {
        Foe,
        None,
        Ahead(i32),
    }
    for (hero, ab, aim) in [
        (HeroId::SPIRIT_BREAKER, Ab::CHARGE_OF_DARKNESS, DashAim::Foe),
        (
            HeroId::STORM_SPIRIT,
            Ab::BALL_LIGHTNING,
            DashAim::Ahead(1500),
        ),
        (HeroId::PRIMAL_BEAST, Ab::ONSLAUGHT, DashAim::Ahead(1000)),
        (HeroId::MORPHLING, Ab::WAVEFORM, DashAim::Ahead(900)),
        (HeroId::FACELESS_VOID, Ab::TIME_WALK, DashAim::Ahead(600)),
        (HeroId::SLARK, Ab::POUNCE, DashAim::None),
        (HeroId::MIRANA, Ab::LEAP, DashAim::None),
        (HeroId::MAGNATAUR, Ab::SKEWER, DashAim::Ahead(900)),
        (
            HeroId::EARTH_SPIRIT,
            Ab::ROLLING_BOULDER,
            DashAim::Ahead(900),
        ),
        (HeroId::TUSK, Ab::SNOWBALL, DashAim::Foe),
    ] {
        let (mut s, [c, d]) = jump_duel([hero, HeroId::AXE], 1300, true, false);
        let st = s.view(c).pos;
        match aim {
            DashAim::Foe => {
                s.hero(c).cast_on(ab, d);
            }
            DashAim::None => {
                s.hero(c).cast(ab);
            }
            DashAim::Ahead(dist) => {
                s.hero(c)
                    .cast_on(ab, offset(st, dist * 7 / 10, dist * 7 / 10));
            }
        }
        let (mut far, t0) = (0i64, s.game_time());
        while s.game_time() - t0 < 4.s() {
            s.advance(100.ms());
            far = far.max(i64::from(st.x.to_int() - s.view(c).pos.x.to_int()).abs());
        }
        assert!(far > 200, "{hero:?} {ab:?} moved {far}");
        assert!(jumps_for(&s, c).is_empty(), "{hero:?} {ab:?}");
    }
}

// =========================================================================
// 6. Summon Lifetimes, Permanent Companions & Illusion Disclosure
// =========================================================================

fn summon_arena(hero: HeroId, replay: bool) -> (TestServer, [SeatHandle; 2]) {
    let mut b = TestServer::arena([
        Seat::rad(hero).level(30).max_abilities().refresh(),
        Seat::dire(HeroId::AXE).east(450),
    ])
    .immortal_heroes(true)
    .with_spectator();
    if replay {
        b = b.with_replay_parity();
    }
    let (mut s, [own, foe]) = b.build();
    s.hero(own).stun(foe, 60.s()).refresh();
    (s, [own, foe])
}

fn timed_clocks(s: &TestServer, seat: SeatHandle, ab: Ab) -> Vec<(u32, u32)> {
    s.view_of(seat)
        .as_view()
        .units
        .iter()
        .flat_map(|u| u.effects.iter())
        .filter(|e| e.id == Ef::TIMED_LIFE && e.inflictor == Some(Inflictor::Ability(ab)))
        .map(|e| {
            let t = e.time.unwrap();
            (t.left.count(), t.total.count())
        })
        .collect()
}

fn assert_summon_expiry(
    s: &mut TestServer,
    own: SeatHandle,
    foe: SeatHandle,
    ab: Ab,
    total: u32,
    count: usize,
) {
    s.wait_until(4.s(), "summon TIMED_LIFE appears", |srv| {
        !timed_clocks(srv, own, ab).is_empty()
    });
    let initial = timed_clocks(s, own, ab);
    assert_eq!(initial.len(), count);
    for &(left, t) in &initial {
        assert_eq!(t, total);
        assert!(left <= total && left + 3 >= total);
    }
    let enemy = timed_clocks(s, foe, ab);
    assert!(!enemy.is_empty() && enemy.iter().all(|&(_, t)| t == total));

    let ids: Vec<EntityId> = s
        .view_of(own)
        .units()
        .filter(|u| {
            u.effects
                .iter()
                .any(|e| e.id == Ef::TIMED_LIFE && e.inflictor == Some(Inflictor::Ability(ab)))
        })
        .map(|u| {
            assert!(!u.is_illusion);
            u.id
        })
        .collect();
    s.advance((f64::from(total) / 30.0 - 0.5).s());
    assert_eq!(timed_clocks(s, own, ab).len(), count);
    s.wait_until(1.5.s(), "summons expire on schedule", |srv| {
        ids.iter().all(|&id| srv.view_of(own).unit(id).is_none())
    });
}

type TbImageSheet = Vec<(bool, Vec<(Option<u32>, Option<u32>)>)>;

fn tb_sheet(s: &TestServer, seat: SeatHandle) -> TbImageSheet {
    let mut rows: Vec<_> = s
        .view_of(seat)
        .as_view()
        .units
        .iter()
        .filter(|u| u.team == Team::Radiant && u.hero == Some(HeroId::TERRORBLADE))
        .map(|u| {
            let clocks = u
                .effects
                .iter()
                .filter_map(|e| match e {
                    EffectView {
                        id: Ef::ILLUSION | Ef::TIMED_LIFE,
                        time,
                        ..
                    } => Some((time.map(|t| t.left.count()), time.map(|t| t.total.count()))),
                    _ => None,
                })
                .collect();
            (u.is_illusion, clocks)
        })
        .collect();
    rows.sort();
    rows
}

#[test]
fn summon_lifetimes_tempest_double_and_primal_split() {
    let (mut s, [aw, foe]) = summon_arena(HeroId::ARC_WARDEN, false);
    let at = offset(s.view(aw).pos, 200, 0);
    s.hero(aw).cast_on(Ab::TEMPEST_DOUBLE, at);
    assert_summon_expiry(&mut s, aw, foe, Ab::TEMPEST_DOUBLE, 720, 1);

    let (mut s, [bm, foe]) = summon_arena(HeroId::BREWMASTER, false);
    let orig = s.view(bm).id;
    s.hero(bm).cast(Ab::PRIMAL_SPLIT);
    assert_summon_expiry(&mut s, bm, foe, Ab::PRIMAL_SPLIT, 720, 3);
    assert_eq!(s.view(bm).id, orig);
}

#[test]
fn summon_lifetimes_serpent_wards_and_leviathans_catch() {
    let (mut s, [ss, foe]) = summon_arena(HeroId::SHADOW_SHAMAN, false);
    let at = offset(s.view(ss).pos, 200, 0);
    s.hero(ss).cast_on(Ab::MASS_SERPENT_WARD, at);
    assert_summon_expiry(&mut s, ss, foe, Ab::MASS_SERPENT_WARD, 1350, 10);

    let (mut s, [th, foe]) = summon_arena(HeroId::TIDEHUNTER, false);
    let foe_id = s.entity_of(th, foe).unwrap();
    let destroy = dotaoss_client_sdk::IssuedOrder::cheat(Cheat::Destroy {
        target: Target::Unit(foe_id),
    });
    let tp = dotaoss_client_sdk::IssuedOrder::cheat(Cheat::Teleport {
        at: offset(ARENA_WEST, -600, 0),
    });
    s.step_seat_orders(&[(th, destroy), (th, tp)]);
    assert_summon_expiry(&mut s, th, foe, Ab::LEVIATHANS_CATCH, 900, 1);
}

#[test]
fn summon_lifetimes_permanent_companions_bear_familiars_meepo() {
    for (hero, ability, kind, expected) in [
        (HeroId::LONE_DRUID, Some(Ab::SPIRIT_BEAR), Uk::CreepHero, 1),
        (HeroId::VISAGE, Some(Ab::SUMMON_FAMILIARS), Uk::CreepHero, 2),
        (HeroId::MEEPO, None, Uk::Hero, 4),
    ] {
        let (mut s, [own, _]) = summon_arena(hero, false);
        let orig = s.view(own).id;
        if let Some(ab) = ability {
            s.hero(own).cast(ab);
        }
        let is_comp = |u: &dotaoss_proto::UnitView| {
            u.team == Team::Radiant
                && u.kind == kind
                && u.id != orig
                && u.owner == Some(SlotId::new(own.index() as u8).expect("slot"))
        };
        s.wait_until(3.s(), "companions spawn", |srv| {
            srv.find_units(own, is_comp).len() == expected
        });
        for u in s.view_of(own).units().filter(|u| is_comp(u.as_view())) {
            assert!(!u.is_illusion && !u.has_effect(Ef::TIMED_LIFE));
        }
    }
}

#[test]
fn summon_lifetimes_terrorblade_conjure_image_and_manta_disclosure() {
    let (mut s, [tb, foe]) = summon_arena(HeroId::TERRORBLADE, true);
    let mark = s.checkpoint();
    s.hero(tb).cast(Ab::CONJURE_IMAGE);
    s.wait_until(2.s(), "Conjure Image spawns", |s| {
        tb_sheet(s, tb).len() == 2
    });
    let own_ci = tb_sheet(&s, tb);
    assert_eq!(own_ci[0], (false, vec![]));
    assert!(own_ci[1].0 && own_ci[1].1[0].1 == Some(1020));
    assert_eq!(
        tb_sheet(&s, foe),
        vec![(false, vec![]), (true, vec![(None, None)])]
    );

    let _ = s.spawn_manta_illusions(tb);
    let own_all = tb_sheet(&s, tb);
    assert_eq!(
        (
            own_all.len(),
            own_all.iter().filter(|(ill, _)| *ill).count()
        ),
        (4, 3)
    );
    assert_eq!(
        tb_sheet(&s, foe),
        vec![
            (false, vec![]),
            (false, vec![]),
            (false, vec![]),
            (true, vec![(None, None)])
        ]
    );
    s.assert_all_replay_parity_since(mark);
}

#[test]
fn snapshot_skipped_ticks_respects_max_decoded_bytes_cap() {
    let (s, [axe, _]) = TestServer::arena_duel_held(HeroId::AXE, HeroId::LION, 250);
    let mut view = (*s.view_of(axe)).clone();
    view.skipped_ticks.clear();
    let evs = vec![
        EventKind::BoughtBack {
            slot: SlotId::of::<0>()
        };
        1_045_000
    ];
    view.skipped_ticks = vec![
        SkippedTick {
            tick: dotaoss_proto::Tick::new(view.tick.index().saturating_sub(2)),
            events: evs.clone(),
        },
        SkippedTick {
            tick: dotaoss_proto::Tick::new(view.tick.index().saturating_sub(1)),
            events: evs,
        },
    ];
    let tick = view.tick;
    let team = view.viewer.unwrap_or(Team::Radiant);
    let frame = encode_frame_to_vec(&ServerMsg::Tick(Box::new(dotaoss_proto::SideRecord::new(
        tick,
        team,
        view,
        Vec::new(),
        Vec::new(),
    ))))
    .expect("encode tick");
    let wire = &frame[4..];
    assert!(wire.len() <= MAX_PAYLOAD_LEN);
    if let Ok(ServerMsg::Tick(decoded)) = decode_payload::<ServerMsg>(wire) {
        let bytes: usize = decoded
            .view
            .skipped_ticks
            .iter()
            .map(|st| st.events.len() * std::mem::size_of::<EventKind>())
            .sum();
        assert!(bytes <= MAX_DECODED_BYTES);
    }
}

#[test]
fn earthshaker_fissure_and_shard_aftershock_pulse_are_projected() {
    use dotaoss_testkit::arena_east;

    let (mut s, [es, _foe]) = TestServer::arena([
        Seat::rad(HeroId::EARTHSHAKER)
            .level(7)
            .skills(&[
                (Ab::FISSURE, 4),
                (Ab::ENCHANT_TOTEM, 1),
                (Ab::AFTERSHOCK, 4),
            ])
            .shard(),
        Seat::dire(HeroId::AXE).east(1800),
    ])
    .passive()
    .build();

    s.hero(es)
        .cast_on(Ab::FISSURE, arena_east(800))
        .until_cast();
    s.advance(200.ms());
    let has_fissure_zone = s
        .view_of(es)
        .ground_zones
        .iter()
        .any(|z| z.inflictor == Inflictor::Ability(Ab::FISSURE));
    assert!(
        has_fissure_zone,
        "Active Fissure barrier must be projected in WorldView.ground_zones"
    );

    let mark = s.checkpoint();
    s.hero(es).cast(Ab::ENCHANT_TOTEM).until_cast();
    s.advance(200.ms());
    let aftershock_landed = s
        .events_for(es)
        .since(mark)
        .all()
        .any(|ev| matches!(ev.kind, EventKind::Landed { inflictor, .. } if inflictor == Inflictor::Ability(Ab::AFTERSHOCK)));
    assert!(
        aftershock_landed,
        "Shard Aftershock pulsing along Fissure must emit an EventKind::Landed event for rendering"
    );
}

#[test]
fn rubick_stolen_fissure_wall_stays_projected_after_spell_swap() {
    use dotaoss_testkit::arena_offset;

    let (mut s, [rubick, es]) = TestServer::arena([
        Seat::rad(HeroId::RUBICK)
            .level(18)
            .learn(Ab::SPELL_STEAL, 3)
            .item("item_refresher"),
        Seat::dire(HeroId::EARTHSHAKER)
            .east(450)
            .level(7)
            .skills(&[(Ab::FISSURE, 4), (Ab::ENCHANT_TOTEM, 1)]),
    ])
    .passive()
    .build();
    s.advance(200.ms());

    // Earthshaker casts Fissure; Rubick steals it and waits for ES's own Fissure to expire.
    s.hero(es)
        .cast_on(Ab::FISSURE, arena_offset(450, 400))
        .until_cast();
    s.hero(rubick).cast_on(Ab::SPELL_STEAL, es).until_cast();
    s.wait_until(3.s(), "Rubick steals Fissure", |s| {
        s.view(rubick)
            .visible_abilities()
            .any(|a| a.id == Ab::FISSURE)
    });
    s.advance(8.5.s());
    assert!(
        !s.view_of(rubick)
            .ground_zones
            .iter()
            .any(|z| z.inflictor == Inflictor::Ability(Ab::FISSURE)),
        "Earthshaker's original Fissure should have expired"
    );

    // Rubick casts his stolen Fissure, then steals Enchant Totem to drop Fissure from his book.
    s.hero(rubick)
        .cast_on(Ab::FISSURE, arena_offset(0, 600))
        .until_cast();
    s.advance(100.ms());
    assert!(
        s.view_of(rubick)
            .ground_zones
            .iter()
            .any(|z| z.inflictor == Inflictor::Ability(Ab::FISSURE)),
        "Rubick's active Fissure must be projected before spell swap"
    );

    s.hero(es).cast(Ab::ENCHANT_TOTEM).until_cast();
    s.hero(rubick).use_item("item_refresher").until_cast();
    s.hero(rubick).cast_on(Ab::SPELL_STEAL, es).until_cast();
    s.wait_until(3.s(), "Rubick swaps stolen spell to Enchant Totem", |s| {
        s.view(rubick)
            .visible_abilities()
            .any(|a| a.id == Ab::ENCHANT_TOTEM)
            && !s
                .view(rubick)
                .visible_abilities()
                .any(|a| a.id == Ab::FISSURE)
    });

    assert!(
        s.view_of(rubick)
            .ground_zones
            .iter()
            .any(|z| z.inflictor == Inflictor::Ability(Ab::FISSURE)),
        "Rubick's active Fissure wall must stay projected after swapping away the stolen spell"
    );
}

#[test]
fn luna_scepter_ally_eclipse_ground_zone_tracks_host_position() {
    use dotaoss_testkit::arena_east;

    let (mut s, [luna, ally, _foe]) = TestServer::arena([
        Seat::rad(HeroId::LUNA)
            .level(18)
            .skills(&[(Ab::LUCENT_BEAM, 4), (Ab::ECLIPSE, 3)])
            .scepter(),
        Seat::rad(HeroId::SVEN).east(400),
        Seat::dire(HeroId::AXE).east(1200),
    ])
    .passive()
    .day()
    .build();

    s.hero(luna)
        .cast_on(Ab::ECLIPSE, ally)
        .until_effect(ally, Ef::ECLIPSE);
    s.advance(200.ms());
    let zone0 = s
        .view_of(luna)
        .ground_zones
        .iter()
        .find(|z| z.inflictor == Inflictor::Ability(Ab::ECLIPSE))
        .copied()
        .expect("Eclipse ground zone present");
    assert_eq!(
        zone0.at,
        s.view(ally).pos,
        "Ally-targeted Eclipse ground zone must center on host Sven, not Vec2::ZERO"
    );

    s.hero(ally).at(arena_east(900)).hold();
    s.advance(200.ms());
    let zone1 = s
        .view_of(luna)
        .ground_zones
        .iter()
        .find(|z| z.inflictor == Inflictor::Ability(Ab::ECLIPSE))
        .copied()
        .expect("Eclipse ground zone still present after host moves");
    assert_eq!(
        zone1.at,
        s.view(ally).pos,
        "Ally-targeted Eclipse ground zone must follow host Sven as Sven moves"
    );
}

#[test]
fn dark_seer_wall_projects_ground_zone() {
    use dotaoss_proto::UnitTemplateId;
    use dotaoss_testkit::{arena_east, arena_offset};

    // Control: Underlord Fiend's Gate DOES project two npc_dota_unit_underlord_portal TwinGate units.
    {
        let (mut s, [ul, _foe]) = TestServer::arena([
            Seat::rad(HeroId::ABYSSAL_UNDERLORD)
                .level(18)
                .learn(Ab::DARK_PORTAL, 3),
            Seat::dire(HeroId::AXE).east(800),
        ])
        .passive()
        .build();
        s.hero(ul)
            .cast_on(Ab::DARK_PORTAL, arena_east(2500))
            .until_cast();
        s.advance(300.ms());
        let portal_tpl = UnitTemplateId::of_key("npc_dota_unit_underlord_portal");
        let portals = s
            .view_of(ul)
            .units
            .iter()
            .filter(|u| u.kind == Uk::TwinGate && u.template == portal_tpl)
            .count();
        assert_eq!(
            portals, 2,
            "Control: Fiend's Gate must project two npc_dota_unit_underlord_portal entities"
        );
    }

    let (mut s, [ds, _foe]) = TestServer::arena([
        Seat::rad(HeroId::DARK_SEER)
            .level(18)
            .learn(Ab::WALL_OF_REPLICA, 3),
        Seat::dire(HeroId::AXE).east(800),
    ])
    .passive()
    .build();
    s.hero(ds)
        .cast_vector(Ab::WALL_OF_REPLICA, arena_east(300), arena_offset(300, 250))
        .until_cast();
    s.advance(200.ms());
    assert!(
        s.view_of(ds)
            .ground_zones
            .iter()
            .any(|z| z.inflictor == Inflictor::Ability(Ab::WALL_OF_REPLICA)),
        "Dark Seer Wall of Replica must be projected in WorldView.ground_zones"
    );
}

#[test]
fn underlord_firestorm_projects_ground_zone() {
    use dotaoss_testkit::arena_east;

    let (mut s, [ul, _foe]) = TestServer::arena([
        Seat::rad(HeroId::ABYSSAL_UNDERLORD)
            .level(7)
            .learn(Ab::FIRESTORM, 4),
        Seat::dire(HeroId::AXE).east(800),
    ])
    .passive()
    .build();
    s.hero(ul)
        .cast_on(Ab::FIRESTORM, arena_east(300))
        .until_cast();
    s.advance(200.ms());
    assert!(
        s.view_of(ul)
            .ground_zones
            .iter()
            .any(|z| z.inflictor == Inflictor::Ability(Ab::FIRESTORM)),
        "Underlord Firestorm must be projected in WorldView.ground_zones"
    );
}

#[test]
fn leshrac_initial_split_earth_projects_ground_zone() {
    use dotaoss_testkit::arena_east;

    let (mut s, [lesh, _foe]) = TestServer::arena([
        Seat::rad(HeroId::LESHRAC)
            .level(7)
            .learn(Ab::SPLIT_EARTH, 4),
        Seat::dire(HeroId::AXE).east(800),
    ])
    .passive()
    .build();
    s.hero(lesh)
        .cast_on(Ab::SPLIT_EARTH, arena_east(300))
        .until_cast();
    s.advance(100.ms());
    assert!(
        s.view_of(lesh)
            .ground_zones
            .iter()
            .any(|z| z.inflictor == Inflictor::Ability(Ab::SPLIT_EARTH)),
        "Leshrac initial Split Earth (0.35s formation) must be projected in WorldView.ground_zones"
    );
}

#[test]
fn world_sights_include_sun_strike_for_caster_and_redact_from_enemy() {
    use dotaoss_testkit::arena_east;

    let (mut s, [inv, foe]) = TestServer::arena([
        Seat::rad(HeroId::INVOKER)
            .level(18)
            .skills(&[(Ab::EXORT, 7)]),
        Seat::dire(HeroId::AXE).east(2200).level(18),
    ])
    .day()
    .with_fog()
    .with_replay_parity()
    .passive()
    .build();
    for _ in 0..3 {
        s.hero(inv).cast(Ab::EXORT).until_cast();
    }
    s.hero(inv).cast(Ab::INVOKE).until_cast();
    let target_spot = arena_east(2200);
    let mark = s.checkpoint();
    s.hero(inv)
        .cast_on(Ab::SUN_STRIKE, target_spot)
        .until_cast();
    s.advance(200.ms());

    let own_sights = &s.view_of(inv).as_view().sights;
    assert!(
        own_sights.iter().any(|sight| sight.team == Team::Radiant
            && sight.at == target_spot
            && sight.radius > 0),
        "Sun Strike dynamic sight must be projected in caster team's WorldView.sights: {own_sights:?}"
    );
    let enemy_sights = &s.view_of(foe).as_view().sights;
    assert!(
        !enemy_sights.iter().any(|sight| sight.team == Team::Radiant),
        "Sun Strike sight must be redacted from enemy WorldView.sights: {enemy_sights:?}"
    );
    s.advance(200.ms());
    s.assert_all_replay_parity_since(mark);
}
