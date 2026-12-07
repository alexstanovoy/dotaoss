//! Protocol-only E2E migration of `view_contract/{channels,client_facts,forced_motion,
//! objective_readiness,objectives,position_jumps,summon_lifetime}.rs` (57 legacy tests).
//!
//! Verifies channel bounds, client fact events & fog permissions, forced movement arcs,
//! objective readiness & legality parity, position discontinuities, and summon/illusion
//! lifetimes through live wire snapshots, `ClientSession` validation, and replay parity.

use bota_client_core::order_legality::{UnknownReason, Verdict};
use bota_core::{DOTA_ID, DOTA_TWIN_GATES, item_by_key, map_of, max_channel_ticks, rules};
use bota_proto::{
    AbilityId, AbilitySlot, Angle, ChannelView, Cheat, ControlKind, EffectId, EffectView, EntityId,
    EventKind, Fixed, FlightEnd, ForcedPhase, HeroId, Inflictor, ItemId, ItemSlot, ObjectiveKind,
    ObjectiveReadiness, ObjectiveSet, Order, RejectReason, RelocationCause, RulePreset, ServerMsg,
    SlotId, StatusFlags, TalentSlot, Target, Team, UnitKind, Vec2, WorldView,
};
use bota_testkit::{ARENA_WEST, SeatHandle, SeatSpec, TestServer, ms, secs};

const MID: Vec2 = Vec2::from_ints(7500, 7500);

fn build_channel_arena(
    solo_mid: bool,
    hero: HeroId,
    target_hero: HeroId,
    ally_hero: Option<HeroId>,
) -> (TestServer, Vec<SeatHandle>) {
    let mut specs = vec![
        SeatSpec::radiant(hero)
            .at(MID)
            .level(30)
            .max_abilities()
            .scepter()
            .shard()
            .refresh(),
        SeatSpec::dire(target_hero)
            .at(MID + Vec2::from_ints(220, 0))
            .level(30),
    ];
    if let Some(ally) = ally_hero {
        specs.push(SeatSpec::radiant(ally).at(MID + Vec2::from_ints(120, 0)));
    }
    let mut builder = TestServer::builder()
        .map(DOTA_ID)
        .no_creeps()
        .all_vision(true)
        .immortal_heroes(true);
    if solo_mid {
        builder = builder.preset(RulePreset::SoloMid);
    }
    let (mut srv, seats) = builder.seats_vec(specs).build();
    for t in 0..TalentSlot::COUNT {
        srv.hero(seats[0]).talent(TalentSlot(t));
    }
    srv.hero(seats[0]).refresh();
    (srv, seats)
}

fn observe_channel(
    srv: &mut TestServer,
    caster: SeatHandle,
    foe: SeatHandle,
    ability: AbilityId,
    target: Target,
    min_elapsed: u32,
) {
    let slot = srv
        .view(caster)
        .abilities
        .iter()
        .position(|a| a.id == ability)
        .map(|i| AbilitySlot(u8::try_from(i).unwrap()))
        .unwrap_or_else(|| panic!("caster missing {ability:?}"));
    srv.hero(caster).order(Order::Cast { slot, target });
    let hides_caster = matches!(
        ability,
        AbilityId::TRICKS_OF_THE_TRADE | AbilityId::PHASE_SHIFT
    );
    let max_dur = secs(f64::from(max_channel_ticks(ability).min(600)) / 30.0 + 2.0);
    let start_t = srv.game_time();
    let mut max_seen_own = 0u32;
    let mut max_seen_enemy = 0u32;
    let mut started = false;
    while srv.game_time() - start_t < max_dur {
        srv.advance(ms(50));
        let own_ch = srv.try_view(caster).and_then(|u| u.channel);
        let foe_view = srv.view_of(foe);
        let foe_bodies: Vec<_> = foe_view
            .units()
            .filter(|u| u.owner == Some(SlotId(caster.index() as u8)) && u.kind == UnitKind::Hero)
            .collect();
        if let Some(ch) = own_ch
            && ch.ability == ability
        {
            started = true;
            max_seen_own = max_seen_own.max(ch.elapsed);
            if hides_caster {
                assert!(
                    foe_view
                        .player(SlotId(caster.index() as u8))
                        .unwrap()
                        .unit
                        .is_none()
                        && foe_bodies.is_empty(),
                    "{ability:?}: enemy saw hidden caster"
                );
            }
        } else if started {
            break;
        }
        if let Some(elapsed) = foe_bodies
            .iter()
            .filter_map(|u| u.channel)
            .filter(|ch| ch.ability == ability)
            .map(|ch| ch.elapsed)
            .max()
        {
            max_seen_enemy = max_seen_enemy.max(elapsed);
        }
    }
    assert!(
        max_seen_own >= min_elapsed,
        "{ability:?}: own max elapsed {max_seen_own} < expected {min_elapsed}"
    );
    if hides_caster {
        assert_eq!(max_seen_enemy, 0, "{ability:?}: enemy channel elapsed");
    } else {
        assert!(
            max_seen_enemy >= min_elapsed,
            "{ability:?}: enemy max elapsed {max_seen_enemy} < expected {min_elapsed}"
        );
    }
}

#[test]
fn channels_bounds_talented_ultimates_outpost_warp_edda_and_orb_casts_validate() {
    #[derive(Clone, Copy)]
    enum Aim {
        Enemy,
        Ally,
        Ground(i32),
        None,
    }
    let cases = [
        (HeroId::SHADOW_SHAMAN, AbilityId::SHACKLES, Aim::Enemy, 160),
        (HeroId::RIKI, AbilityId::TRICKS_OF_THE_TRADE, Aim::Ally, 80),
        (HeroId::WARLOCK, AbilityId::UPHEAVAL, Aim::Ground(200), 460),
        (HeroId::PRIMAL_BEAST, AbilityId::PULVERIZE, Aim::Enemy, 55),
        (HeroId::PUCK, AbilityId::PHASE_SHIFT, Aim::None, 85),
        (HeroId::LICH, AbilityId::SINISTER_GAZE, Aim::Enemy, 50),
        (HeroId::BANE, AbilityId::FIENDS_GRIP, Aim::Enemy, 160),
        (HeroId::PUDGE, AbilityId::DISMEMBER, Aim::Enemy, 70),
        (HeroId::CHEN, AbilityId::HAND_OF_GOD, Aim::None, 165),
    ];
    for (hero, ability, aim, min_elapsed) in cases {
        let ally = matches!(aim, Aim::Ally).then_some(HeroId::SVEN);
        let (mut srv, seats) = build_channel_arena(true, hero, HeroId::PUDGE, ally);
        let target = match aim {
            Aim::Enemy => Target::Unit(srv.entity_of(seats[0], seats[1]).unwrap()),
            Aim::Ally => Target::Unit(srv.entity_of(seats[0], seats[2]).unwrap()),
            Aim::Ground(dx) => Target::Pos(MID + Vec2::from_ints(dx, 0)),
            Aim::None => Target::None,
        };
        observe_channel(&mut srv, seats[0], seats[1], ability, target, min_elapsed);
    }

    // Tinker Keen Teleport to allied Outpost & Underlord Fiend's Gate warp channel.
    let (mut srv_t, seats_t) = build_channel_arena(false, HeroId::TINKER, HeroId::PUDGE, None);
    let outpost = srv_t
        .find_unit(seats_t[0], |u| {
            u.team == Team::Radiant && u.kind == UnitKind::Outpost
        })
        .expect("Radiant outpost");
    let outpost_id = srv_t.unit_view(outpost).id;
    observe_channel(
        &mut srv_t,
        seats_t[0],
        seats_t[1],
        AbilityId::KEEN_TELEPORT,
        Target::Unit(outpost_id),
        95,
    );

    let (mut srv_u, seats_u) =
        build_channel_arena(false, HeroId::ABYSSAL_UNDERLORD, HeroId::PUDGE, None);
    srv_u
        .hero(seats_u[0])
        .cast_on(AbilityId::DARK_PORTAL, MID + Vec2::from_ints(2000, 0))
        .until_cast();
    srv_u.wait_until(secs(3.0), "Fiend's Gate opens", |s| {
        s.find_unit(seats_u[0], |u| {
            u.kind == UnitKind::TwinGate && u.team == Team::Radiant
        })
        .is_some()
    });
    let portal = srv_u
        .find_unit(seats_u[0], |u| {
            u.kind == UnitKind::TwinGate
                && u.team == Team::Radiant
                && u.pos.within(MID, Fixed::from_int(500))
        })
        .expect("near Fiend's Gate endpoint");
    let portal_id = srv_u.unit_view(portal).id;
    srv_u.hero(seats_u[0]).order(Order::Move {
        target: Target::Unit(portal_id),
    });
    let mut max_warp = 0u32;
    let warp_start = srv_u.game_time();
    while srv_u.game_time() - warp_start < secs(3.6) {
        srv_u.advance(ms(50));
        if let Some(ch) = srv_u.view(seats_u[0]).channel
            && ch.ability == AbilityId::TWIN_GATE_WARP
        {
            max_warp = max_warp.max(ch.elapsed);
        }
    }
    assert!(
        max_warp >= 75,
        "Fiend's Gate warp channel reached {max_warp} (< 75)"
    );

    // Lich Eldwurm's Edda rank-5 Sinister Gaze.
    let (mut srv_l, seats_l) = build_channel_arena(true, HeroId::LICH, HeroId::PUDGE, None);
    let gaze_slot = srv_l
        .view(seats_l[0])
        .abilities
        .iter()
        .position(|a| a.id == AbilityId::SINISTER_GAZE)
        .map(|i| AbilitySlot(u8::try_from(i).unwrap()))
        .unwrap();
    srv_l.hero(seats_l[0]).item(ItemId::ELDWURMS_EDDA);
    srv_l
        .hero(seats_l[0])
        .order(Order::ConsumeEdda { slot: gaze_slot });
    assert_eq!(
        srv_l.view(seats_l[0]).abilities[usize::from(gaze_slot.0)].level,
        Some(5)
    );
    let foe_id = srv_l.entity_of(seats_l[0], seats_l[1]).unwrap();
    observe_channel(
        &mut srv_l,
        seats_l[0],
        seats_l[1],
        AbilityId::SINISTER_GAZE,
        Target::Unit(foe_id),
        65,
    );

    // ChannelOutOfRange validation boundary: bound accepted, bound + 1 rejected.
    let (srv_c, seats_c) = build_channel_arena(true, HeroId::SHADOW_SHAMAN, HeroId::PUDGE, None);
    let bound = max_channel_ticks(AbilityId::SHACKLES);
    let uid = srv_c.view(seats_c[0]).id;
    let mut at_bound = srv_c.view_of(seats_c[0]).as_view().clone();
    at_bound.tick += 1;
    let h_ok = at_bound.units.iter_mut().find(|u| u.id == uid).unwrap();
    h_ok.statuses.bits |= StatusFlags::CHANNELLING;
    h_ok.channel = Some(ChannelView {
        ability: AbilityId::SHACKLES,
        elapsed: bound,
    });
    let mut ok_session = srv_c.session(seats_c[0]).clone();
    ok_session
        .ingest(ServerMsg::Snapshot { view: at_bound }, &mut ())
        .expect("elapsed == bound accepted");
    let mut bad = srv_c.view_of(seats_c[0]).as_view().clone();
    bad.tick += 1;
    let h_bad = bad.units.iter_mut().find(|u| u.id == uid).unwrap();
    h_bad.statuses.bits |= StatusFlags::CHANNELLING;
    h_bad.channel = Some(ChannelView {
        ability: AbilityId::SHACKLES,
        elapsed: bound + 1,
    });
    let mut bad_session = srv_c.session(seats_c[0]).clone();
    let err = bad_session
        .ingest(ServerMsg::Snapshot { view: bad }, &mut ())
        .expect_err("elapsed > bound rejected");
    assert!(
        err.to_string()
            .contains("is outside its declared duration or lacks its channel status"),
        "{err}"
    );

    // Manual Arcane Orb & Glaives of Wisdom casts land without CastOutOfRange.
    for (hero, ability) in [
        (HeroId::OBSIDIAN_DESTROYER, AbilityId::ARCANE_ORB),
        (HeroId::SILENCER, AbilityId::GLAIVES_OF_WISDOM),
    ] {
        let (mut srv_o, seats_o) = build_channel_arena(true, hero, HeroId::PUDGE, None);
        let before = srv_o.view(seats_o[1]).hp;
        srv_o.hero(seats_o[0]).cast_on(ability, seats_o[1]);
        srv_o.wait_until(secs(2.0), "orb cast deals damage", |s| {
            s.view(seats_o[1]).hp < before
        });
    }
}

fn caster_room(hero: HeroId) -> (TestServer, [SeatHandle; 2]) {
    let east = MID + Vec2::from_ints(500, 0);
    TestServer::builder()
        .map(DOTA_ID)
        .no_creeps()
        .day()
        .with_replay_parity()
        .seats([
            SeatSpec::radiant(hero).at(MID).facing(east).level(6),
            SeatSpec::dire(HeroId::AXE).at(Vec2::from_ints(10300, 8500)),
        ])
        .build()
}

#[test]
fn client_facts_zones_skillshots_wards_death_pose_cast_geometry_powershot_and_disjoint() {
    // 1) Arena of Blood ground zone at cast point with radius 550 & formation 3, hidden in fog.
    let (mut srv, [mars, dire]) = caster_room(HeroId::MARS);
    let center = MID + Vec2::from_ints(300, 0);
    srv.hero(mars).learn(AbilityId::ARENA_OF_BLOOD, 1);
    srv.hero(mars)
        .cast_on(AbilityId::ARENA_OF_BLOOD, center)
        .until_cast();
    let zone = srv
        .view_of(mars)
        .as_view()
        .ground_zones
        .iter()
        .find(|z| z.ability == AbilityId::ARENA_OF_BLOOD)
        .expect("Arena ground zone");
    assert_eq!(zone.center, center);
    assert_eq!(zone.radius, 550);
    assert!(zone.remaining_ticks > 150 && zone.remaining_ticks <= 165);
    assert!(zone.formation_ticks <= 3);
    assert!(
        srv.view_of(dire)
            .as_view()
            .ground_zones
            .iter()
            .all(|z| z.ability != AbilityId::ARENA_OF_BLOOD)
    );

    // 2) Linear skillshots (Mars Spear 1400, Mirana Arrow 900, Pudge Hook 1600): launch, pace, expiry.
    for (hero, ability, speed) in [
        (HeroId::MARS, AbilityId::MARS_SPEAR, 1400),
        (HeroId::MIRANA, AbilityId::SACRED_ARROW, 900),
        (HeroId::PUDGE, AbilityId::MEAT_HOOK, 1600),
    ] {
        let (mut s, [c, d]) = caster_room(hero);
        let aim = MID + Vec2::from_ints(300, 0);
        s.hero(c).learn(ability, 1);
        s.clear_events();
        s.hero(c).cast_on(ability, aim);
        s.wait_until(secs(2.0), "skillshot launches", |srv| {
            srv.events_for(c).raw().iter().map(|ev| &ev.kind).any(|e| {
                matches!(
                    e,
                    EventKind::ProjectileLaunched {
                        inflictor: Some(Inflictor::Ability(id)),
                        ..
                    } if *id == ability
                )
            })
        });
        let (missile, pace, facing) = s
            .events_for(c)
            .raw()
            .iter()
            .map(|ev| &ev.kind)
            .find_map(|e| match *e {
                EventKind::ProjectileLaunched {
                    missile,
                    inflictor: Some(Inflictor::Ability(id)),
                    speed,
                    facing,
                    ..
                } if id == ability => Some((missile, speed, facing)),
                _ => None,
            })
            .unwrap();
        assert_eq!((pace, facing), (Fixed::from_int(speed), Angle::default()));
        let proj = *s
            .view_of(c)
            .as_view()
            .projectile(missile)
            .expect("published projectile");
        assert_eq!(proj.inflictor, Some(Inflictor::Ability(ability)));
        assert_eq!(proj.team, Team::Radiant);
        assert!(!proj.homing && proj.target.is_none());
        assert_eq!(proj.pos.y, aim.y);
        assert!(
            !s.view_of(d)
                .as_view()
                .projectiles
                .iter()
                .any(|p| p.inflictor == proj.inflictor)
        );
        s.wait_until(secs(6.0), "skillshot expires", |srv| {
            srv.view_of(c).as_view().projectile(missile).is_none()
        });
        assert_eq!(
            s.events_for(c)
                .raw()
                .iter()
                .map(|ev| &ev.kind)
                .filter(|e| matches!(
                    e,
                    EventKind::ProjectileEnded {
                        missile: m,
                        target: None,
                        reason: FlightEnd::Expired,
                        ..
                    } if *m == missile
                ))
                .count(),
            1
        );
    }

    // 3) Cast geometry fog permissions (live + replay): Dire sees Mars at MID via night vision (800),
    //    while aim 300 east (1050 from Dire) lies in fog -> Dire gets point=None, level=None, facing=Some(0).
    let east = MID + Vec2::from_ints(500, 0);
    let aim = MID + Vec2::from_ints(300, 0);
    let (mut srv_g, [m_g, d_g]) = TestServer::builder()
        .map(DOTA_ID)
        .no_creeps()
        .night()
        .with_replay_parity()
        .seats([
            SeatSpec::radiant(HeroId::MARS)
                .at(MID)
                .facing(east)
                .level(6)
                .learn(AbilityId::ARENA_OF_BLOOD, 1),
            SeatSpec::dire(HeroId::AXE).at(MID - Vec2::from_ints(750, 0)),
        ])
        .build();
    let mark_g = srv_g.checkpoint();
    assert!(
        srv_g.view_of(d_g).seat_hero(m_g).is_some(),
        "Dire sees Mars"
    );
    srv_g
        .hero(m_g)
        .cast_on(AbilityId::ARENA_OF_BLOOD, aim)
        .until_cast();
    let cast_geom = |seat: SeatHandle| {
        srv_g
            .events_for(seat)
            .raw()
            .iter()
            .map(|ev| &ev.kind)
            .find_map(|e| match e {
                EventKind::AbilityCast {
                    ability: AbilityId::ARENA_OF_BLOOD,
                    point,
                    target,
                    facing,
                    level,
                    audience: None,
                    ..
                } => Some((*point, target.as_deref().copied(), *facing, *level)),
                _ => None,
            })
            .expect("visible cast")
    };
    assert_eq!(
        cast_geom(m_g),
        (Some(aim), None, Some(Angle::default()), Some(1))
    );
    assert_eq!(cast_geom(d_g), (None, None, Some(Angle::default()), None));
    srv_g.assert_all_replay_parity_since(mark_g);

    // 4) Mass Serpent Ward: 10 WardCombat summons with exact summoner & UnitSpawned, hidden in fog.
    let (mut srv_w, [ss, d_w]) = caster_room(HeroId::SHADOW_SHAMAN);
    let mark_w = srv_w.checkpoint();
    let cause = Some(Inflictor::Ability(AbilityId::MASS_SERPENT_WARD));
    srv_w.hero(ss).learn(AbilityId::MASS_SERPENT_WARD, 1);
    srv_w
        .hero(ss)
        .cast_on(AbilityId::MASS_SERPENT_WARD, MID + Vec2::from_ints(300, 0))
        .until_cast();
    srv_w.wait_until(secs(2.0), "serpent wards spawn", |s| {
        s.view_of(ss)
            .units()
            .filter(|u| u.summoned_by == cause)
            .count()
            == 10
    });
    let caster_id = srv_w.view(ss).id;
    let wards: Vec<_> = srv_w
        .view_of(ss)
        .units()
        .filter(|u| u.summoned_by == cause)
        .map(|u| u.as_view().clone())
        .collect();
    assert_eq!(wards.len(), 10);
    for w in &wards {
        assert_eq!(w.kind, UnitKind::WardCombat);
        assert!(srv_w.events_for(ss).raw().iter().map(|ev| &ev.kind).any(|e| matches!(
            e,
            EventKind::UnitSpawned {
                unit,
                source,
                inflictor,
                at,
                audience: None,
                ..
            } if *unit == w.id && source.as_deref() == Some(&caster_id) && *inflictor == cause && *at == w.pos
        )));
    }
    assert!(
        srv_w
            .events_for(d_w)
            .raw()
            .iter()
            .map(|ev| &ev.kind)
            .all(|e| !matches!(
                e,
                EventKind::UnitSpawned {
                    kind: UnitKind::WardCombat,
                    ..
                }
            ))
    );
    srv_w.assert_all_replay_parity_since(mark_w);

    // 5) Fogged death: announces Died globally, UnitDeathPose & UnitRespawned to own side only.
    let (mut srv_d, [m_d, d_d]) = caster_room(HeroId::MARS);
    let mark_d = srv_d.checkpoint();
    let (m_id, m_pos, m_face) = {
        let u = srv_d.view(m_d);
        (u.id, u.pos, u.facing)
    };
    srv_d.clear_events();
    srv_d.hero(m_d).suicide();
    assert!(
        srv_d
            .events_for(m_d)
            .raw()
            .iter()
            .map(|ev| &ev.kind)
            .any(|e| matches!(
                e,
                EventKind::UnitDeathPose {
                    unit,
                    at,
                    facing,
                    audience: None,
                } if (*unit, *at, *facing) == (m_id, m_pos, m_face)
            ))
    );
    assert!(
        srv_d
            .events_for(d_d)
            .raw()
            .iter()
            .map(|ev| &ev.kind)
            .any(|e| matches!(e, EventKind::Died { .. }))
    );
    assert!(
        srv_d
            .events_for(d_d)
            .raw()
            .iter()
            .map(|ev| &ev.kind)
            .all(|e| !matches!(e, EventKind::UnitDeathPose { .. }))
    );
    srv_d.hero(m_d).respawn();
    let (alive_id, spawn_at) = {
        let u = srv_d.view(m_d);
        (u.id, u.pos)
    };
    assert!(
        srv_d
            .events_for(m_d)
            .raw()
            .iter()
            .map(|ev| &ev.kind)
            .any(|e| matches!(
                e,
                EventKind::UnitRespawned {
                    unit,
                    at,
                    facing,
                    audience: None,
                } if (*unit, *at, *facing) == (alive_id, spawn_at, Angle::default())
            ))
    );
    assert!(
        srv_d
            .events_for(d_d)
            .raw()
            .iter()
            .map(|ev| &ev.kind)
            .all(|e| !matches!(e, EventKind::UnitRespawned { .. }))
    );
    srv_d.assert_all_replay_parity_since(mark_d);

    // 6) Unit-targeted cast identifies target & level to own side, redacts both for enemy.
    let (mut srv_u, [slardar, axe_u]) = caster_room(HeroId::SLARDAR);
    let mark_u = srv_u.checkpoint();
    srv_u.hero(axe_u).at(MID + Vec2::from_ints(450, 0));
    srv_u.hero(slardar).learn(AbilityId::CORROSIVE_HAZE, 1);
    let axe_id_for_rad = srv_u.entity_of(slardar, axe_u).unwrap();
    srv_u
        .hero(slardar)
        .cast_on(AbilityId::CORROSIVE_HAZE, axe_u)
        .until_cast();
    let unit_cast = |seat: SeatHandle| {
        srv_u
            .events_for(seat)
            .raw()
            .iter()
            .map(|ev| &ev.kind)
            .find_map(|e| match e {
                EventKind::AbilityCast {
                    ability: AbilityId::CORROSIVE_HAZE,
                    point,
                    target,
                    facing,
                    level,
                    audience: None,
                    ..
                } => Some((*point, target.as_deref().copied(), *facing, *level)),
                _ => None,
            })
            .expect("Corrosive Haze cast")
    };
    assert_eq!(
        unit_cast(slardar),
        (None, Some(axe_id_for_rad), Some(Angle::default()), Some(1))
    );
    assert_eq!(unit_cast(axe_u), (None, None, Some(Angle::default()), None));
    srv_u.assert_all_replay_parity_since(mark_u);

    // 7) Powershot publishes full flight after 1s channel (speed 3000, range 3000).
    let (mut srv_p, [wr, _]) = caster_room(HeroId::WINDRUNNER);
    srv_p.hero(wr).learn(AbilityId::POWERSHOT, 1);
    srv_p.clear_events();
    srv_p
        .hero(wr)
        .cast_on(AbilityId::POWERSHOT, MID + Vec2::from_ints(300, 0));
    srv_p.wait_until(secs(2.0), "Powershot launches after channel", |s| {
        s.events_for(wr).raw().iter().map(|ev| &ev.kind).any(|e| {
            matches!(
                e,
                EventKind::ProjectileLaunched {
                    inflictor: Some(Inflictor::Ability(AbilityId::POWERSHOT)),
                    ..
                }
            )
        })
    });
    let (p_id, p_from, p_speed, p_face) = srv_p
        .events_for(wr)
        .raw()
        .iter()
        .map(|ev| &ev.kind)
        .find_map(|e| match *e {
            EventKind::ProjectileLaunched {
                missile,
                inflictor: Some(Inflictor::Ability(AbilityId::POWERSHOT)),
                from,
                speed,
                facing,
                ..
            } => Some((missile, from, speed, facing)),
            _ => None,
        })
        .unwrap();
    assert_eq!(
        (p_from, p_speed, p_face),
        (MID, Fixed::from_int(3000), Angle::default())
    );
    srv_p.wait_until(secs(2.0), "Powershot expires at range 3000", |s| {
        s.view_of(wr).as_view().projectile(p_id).is_none()
    });
    let end = MID + Vec2::from_ints(3000, 0);
    assert!(
        srv_p
            .events_for(wr)
            .raw()
            .iter()
            .map(|ev| &ev.kind)
            .any(|e| matches!(
                e,
                EventKind::ProjectileEnded {
                    missile,
                    at,
                    target: None,
                    reason: FlightEnd::Expired,
                    ..
                } if *missile == p_id && *at == end
            ))
    );

    // 8) Blink disjoints ranged attack at last airborne position (live + replay).
    let (mut srv_b, [drow, axe_b]) = caster_room(HeroId::DROW_RANGER);
    let mark_b = srv_b.checkpoint();
    srv_b
        .hero(axe_b)
        .item(ItemId::BLINK_DAGGER)
        .at(MID + Vec2::from_ints(500, 0));
    let drow_id_for_axe = srv_b.entity_of(axe_b, drow).unwrap();
    let axe_id = srv_b.view(axe_b).id;
    srv_b.hero(drow).attack(axe_b);
    srv_b.wait_until(secs(2.0), "Drow arrow in flight", |s| {
        s.view_of(axe_b).as_view().projectiles.iter().any(|p| {
            p.source == Some(drow_id_for_axe) && p.target == Some(axe_id) && p.inflictor.is_none()
        })
    });
    let shot = *srv_b
        .view_of(axe_b)
        .as_view()
        .projectiles
        .iter()
        .find(|p| {
            p.source == Some(drow_id_for_axe) && p.target == Some(axe_id) && p.inflictor.is_none()
        })
        .unwrap();
    let hp_before = srv_b.view(axe_b).hp;
    let aim_blink = bota_core::point_ahead(
        srv_b.view(axe_b).pos,
        srv_b.view(axe_b).facing,
        Fixed::from_int(300),
    );
    srv_b
        .hero(axe_b)
        .use_item_on(ItemId::BLINK_DAGGER, aim_blink);
    srv_b.wait_until(secs(1.0), "Blink disjoints projectile", |s| {
        s.view_of(axe_b).as_view().projectile(shot.id).is_none()
    });
    assert_eq!(srv_b.view(axe_b).hp, hp_before);
    assert!(
        srv_b
            .events_for(axe_b)
            .raw()
            .iter()
            .map(|ev| &ev.kind)
            .any(|e| matches!(
                e,
                EventKind::ProjectileEnded {
                    missile,
                    target: Some(unit),
                    reason: FlightEnd::Disjointed,
                    audience: None,
                    ..
                } if (*missile, *unit) == (shot.id, axe_id)
            ))
    );
    srv_b.assert_all_replay_parity_since(mark_b);
}

fn record_forced_for(
    srv: &mut TestServer,
    dur: std::time::Duration,
    seen: &mut Vec<(AbilityId, ForcedPhase)>,
) {
    let start = srv.game_time();
    while srv.game_time() - start < dur {
        srv.advance(ms(50));
        for u in srv.full_view().units() {
            if let Some(f) = u.forced {
                let entry = (f.ability, f.phase);
                if !seen.contains(&entry) {
                    seen.push(entry);
                }
            }
        }
    }
}

fn record_lifts_for(srv: &mut TestServer, dur: std::time::Duration) -> Vec<EffectId> {
    let mut lifts = Vec::new();
    let start = srv.game_time();
    while srv.game_time() - start < dur {
        srv.advance(ms(50));
        for u in srv.full_view().units() {
            let Some(f) = u.forced else { continue };
            if f.ability != AbilityId(0) || f.phase != ForcedPhase::Airborne {
                continue;
            }
            for e in &u.effects {
                if !lifts.contains(&e.id) {
                    lifts.push(e.id);
                }
            }
        }
    }
    lifts
}

fn prep_forced_duel(hero: HeroId) -> (TestServer, [SeatHandle; 2]) {
    TestServer::builder()
        .map(DOTA_ID)
        .preset(RulePreset::SoloMid)
        .no_creeps()
        .all_vision(true)
        .with_spectator()
        .seats([
            SeatSpec::radiant(hero)
                .at(MID)
                .level(25)
                .max_abilities()
                .refresh(),
            SeatSpec::dire(HeroId::AXE)
                .at(MID + Vec2::from_ints(220, 0))
                .level(25)
                .max_abilities(),
        ])
        .build()
}

#[test]
fn forced_motion_5v5_and_all_airborne_knockback_lift_producers_validate_in_sessions() {
    // 1) 5v5 multi-hero attack-move clash passes all 10 client sessions + spectator validation.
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
            let dx = if i < 5 { -250 } else { 250 };
            SeatSpec::new(team, hero)
                .at(mid5 + Vec2::from_ints(dx, (i as i32 % 5) * 90))
                .level(16)
                .max_abilities()
        })
        .collect();
    let (mut srv5, seats5) = TestServer::builder()
        .map(DOTA_ID)
        .no_creeps()
        .with_spectator()
        .seats_vec(specs)
        .build();
    let t0 = srv5.game_time();
    for &s in &seats5 {
        srv5.hero(s).attack(mid5);
    }
    srv5.advance(secs(2.0));
    assert!(srv5.game_time() >= t0 + secs(2.0));

    // 2) Targeted forced movement producers (17 hero abilities + Cyclone) emit validated ForcedView.
    #[derive(Clone, Copy)]
    enum CastT {
        None,
        Enemy,
        Pos(i32, i32),
        VectorEnemy,
    }
    let cases = [
        (HeroId::SLARK, AbilityId::POUNCE, CastT::None),
        (
            HeroId::CRYSTAL_MAIDEN,
            AbilityId::CRYSTAL_CLONE,
            CastT::Pos(200, 0),
        ),
        (HeroId::MARCI, AbilityId::MARCI_DISPOSE, CastT::Enemy),
        (HeroId::MARCI, AbilityId::MARCI_REBOUND, CastT::VectorEnemy),
        (
            HeroId::EARTHSHAKER,
            AbilityId::ENCHANT_TOTEM,
            CastT::Pos(350, 0),
        ),
        (
            HeroId::SNIPER,
            AbilityId::CONCUSSIVE_GRENADE,
            CastT::Pos(200, 0),
        ),
        (HeroId::BATRIDER, AbilityId::FLAMEBREAK, CastT::Pos(220, 0)),
        (HeroId::BEASTMASTER, AbilityId::PRIMAL_ROAR, CastT::Enemy),
        (HeroId::ENCHANTRESS, AbilityId::BUNNY_HOP, CastT::None),
        (
            HeroId::RINGMASTER,
            AbilityId::WHEEL_OF_WONDER,
            CastT::Pos(300, 0),
        ),
        (HeroId::LARGO, AbilityId::CATCHY_LICK, CastT::Enemy),
        (HeroId::TINY, AbilityId::TINY_TOSS, CastT::Enemy),
        (HeroId::PUDGE, AbilityId::MEAT_HOOK, CastT::Pos(220, 0)),
        (HeroId::LION, AbilityId::EARTH_SPIKE, CastT::Enemy),
        (
            HeroId::NYX_ASSASSIN,
            AbilityId::NYX_IMPALE,
            CastT::Pos(220, 0),
        ),
        (HeroId::MAGNATAUR, AbilityId::SKEWER, CastT::Pos(400, 0)),
        (HeroId::SNAPFIRE, AbilityId::FIRESNAP_COOKIE, CastT::Enemy),
    ];
    let mut seen = Vec::new();
    for (hero, ability, kind) in cases {
        let (mut s, [c, d]) = prep_forced_duel(hero);
        if matches!(
            ability,
            AbilityId::CONCUSSIVE_GRENADE | AbilityId::CRYSTAL_CLONE | AbilityId::BUNNY_HOP
        ) {
            s.hero(c).shard();
        }
        if ability == AbilityId::ENCHANT_TOTEM {
            s.hero(c).scepter();
        }
        s.hero(c).refresh();
        let slot = s
            .view(c)
            .abilities
            .iter()
            .position(|a| a.id == ability)
            .map(|i| AbilitySlot(u8::try_from(i).unwrap()))
            .unwrap();
        let d_id = s.entity_of(c, d).unwrap();
        let target = match kind {
            CastT::None => Target::None,
            CastT::Enemy => Target::Unit(d_id),
            CastT::Pos(dx, dy) => Target::Pos(MID + Vec2::from_ints(dx, dy)),
            CastT::VectorEnemy => Target::VectorUnit {
                unit: d_id,
                end: MID + Vec2::from_ints(600, 0),
            },
        };
        let _ = s.hero(c).try_order(Order::Cast { slot, target });
        record_forced_for(&mut s, secs(1.5), &mut seen);
    }
    let (mut s_cyc, [lion, axe_c]) = prep_forced_duel(HeroId::LION);
    s_cyc.hero(lion).item(ItemId::CYCLONE);
    s_cyc.hero(lion).use_item_on(ItemId::CYCLONE, axe_c);
    record_forced_for(&mut s_cyc, secs(1.0), &mut seen);
    for req in [
        (AbilityId(0), ForcedPhase::Airborne),
        (AbilityId::POUNCE, ForcedPhase::Airborne),
        (AbilityId::CRYSTAL_CLONE, ForcedPhase::Airborne),
        (AbilityId::MARCI_DISPOSE, ForcedPhase::Airborne),
        (AbilityId::ENCHANT_TOTEM, ForcedPhase::Airborne),
        (AbilityId::FLAMEBREAK, ForcedPhase::Airborne),
        (AbilityId::BUNNY_HOP, ForcedPhase::Airborne),
        (AbilityId::CATCHY_LICK, ForcedPhase::Airborne),
    ] {
        assert!(seen.contains(&req), "missing {req:?} in {seen:?}");
    }

    // 3) Monkey King Boundless Strike leap + static bounds for Tinker/MK/Marci.
    let (mut s_mk, [mk, _]) = prep_forced_duel(HeroId::MONKEY_KING);
    s_mk.hero(mk).shard();
    let bs_slot = s_mk
        .view(mk)
        .abilities
        .iter()
        .position(|a| a.id == AbilityId::BOUNDLESS_STRIKE)
        .map(|i| AbilitySlot(u8::try_from(i).unwrap()))
        .unwrap();
    s_mk.hero(mk).order(Order::ToggleAuto { slot: bs_slot });
    s_mk.hero(mk)
        .cast_on(AbilityId::BOUNDLESS_STRIKE, MID + Vec2::from_ints(400, 0));
    let mut mk_seen = Vec::new();
    record_forced_for(&mut s_mk, secs(1.2), &mut mk_seen);
    assert!(mk_seen.contains(&(AbilityId::BOUNDLESS_STRIKE, ForcedPhase::Airborne)));
    assert!(
        bota_core::forced_movement_bounds(AbilityId::DEPLOY_TURRETS, ForcedPhase::Airborne, false)
            .is_some()
    );
    assert!(
        bota_core::forced_movement_bounds(AbilityId::TREE_DANCE, ForcedPhase::Airborne, false)
            .is_some()
    );
    assert!(
        bota_core::forced_movement_bounds(AbilityId::PRIMAL_SPRING, ForcedPhase::Airborne, false)
            .is_some()
    );
    assert_eq!(bota_core::MARCI_FORCED_HEIGHT, 250);

    // 4) Huskar Inner Fire, Tusk Walrus Kick, Mars Arena Spear, Snapfire Scatterblast talent.
    let (mut s_h, [husk, _]) = prep_forced_duel(HeroId::HUSKAR);
    s_h.hero(husk).cast(AbilityId::INNER_FIRE);
    let mut h_seen = Vec::new();
    record_forced_for(&mut s_h, secs(1.5), &mut h_seen);
    assert!(h_seen.contains(&(AbilityId::INNER_FIRE, ForcedPhase::Airborne)));

    let (mut s_tk, [tusk, axe_tk]) = prep_forced_duel(HeroId::TUSK);
    s_tk.hero(tusk).scepter().refresh();
    s_tk.hero(tusk).cast_on(AbilityId::WALRUS_KICK, axe_tk);
    let mut tk_seen = Vec::new();
    record_forced_for(&mut s_tk, secs(1.5), &mut tk_seen);
    assert!(tk_seen.contains(&(AbilityId::WALRUS_KICK, ForcedPhase::Airborne)));

    let (mut s_m, [mars_f, axe_m]) = prep_forced_duel(HeroId::MARS);
    s_m.hero(axe_m).at(MID + Vec2::from_ints(490, 120));
    s_m.hero(mars_f).cast_on(AbilityId::ARENA_OF_BLOOD, MID);
    let mut m_seen = Vec::new();
    record_forced_for(&mut s_m, secs(1.5), &mut m_seen);
    assert!(m_seen.contains(&(AbilityId::ARENA_OF_BLOOD, ForcedPhase::Airborne)));

    let (mut s_sn, [snap, _]) = prep_forced_duel(HeroId::SNAPFIRE);
    s_sn.hero(snap)
        .level(30)
        .max_abilities()
        .talent(TalentSlot(4))
        .refresh();
    s_sn.hero(snap)
        .cast_on(AbilityId::SCATTERBLAST, MID + Vec2::from_ints(650, 0));
    let mut sn_seen = Vec::new();
    record_forced_for(&mut s_sn, secs(1.5), &mut sn_seen);
    assert!(sn_seen.contains(&(AbilityId::SCATTERBLAST, ForcedPhase::Airborne)));

    // 5) Brewmaster Fire Cinder Dash & Storm Cyclone, plus Invoker Tornado lift.
    let (mut s_b1, [brew1, axe_b1]) = prep_forced_duel(HeroId::BREWMASTER);
    s_b1.hero(brew1).cast(AbilityId::PRIMAL_SPLIT);
    s_b1.wait_until(secs(2.0), "Fire brewling spawns", |s| {
        s.find_unit(brew1, |u| {
            u.abilities.iter().any(|a| a.id == AbilityId::CINDER_DASH)
        })
        .is_some()
    });
    let fire = s_b1.controlled_with_ability(brew1, AbilityId::CINDER_DASH);
    s_b1.unit(fire).cast_on(AbilityId::CINDER_DASH, axe_b1);
    let mut b1_seen = Vec::new();
    record_forced_for(&mut s_b1, secs(1.5), &mut b1_seen);
    assert!(b1_seen.contains(&(AbilityId::CINDER_DASH, ForcedPhase::Airborne)));

    let (mut s_b2, [brew2, axe_b2]) = prep_forced_duel(HeroId::BREWMASTER);
    s_b2.hero(brew2).cast(AbilityId::PRIMAL_SPLIT);
    s_b2.wait_until(secs(2.0), "Storm brewling spawns", |s| {
        s.find_unit(brew2, |u| {
            u.abilities.iter().any(|a| a.id == AbilityId::STORM_CYCLONE)
        })
        .is_some()
    });
    let storm = s_b2.controlled_with_ability(brew2, AbilityId::STORM_CYCLONE);
    s_b2.unit(storm).cast_on(AbilityId::STORM_CYCLONE, axe_b2);
    let storm_lifts = record_lifts_for(&mut s_b2, secs(1.5));
    assert!(storm_lifts.contains(&EffectId::STORM_CYCLONE));

    let (mut s_inv, [inv, _]) = prep_forced_duel(HeroId::INVOKER);
    for slot in [
        AbilitySlot(1),
        AbilitySlot(1),
        AbilitySlot(0),
        AbilitySlot(5),
    ] {
        s_inv.hero(inv).order(Order::Cast {
            slot,
            target: Target::None,
        });
    }
    assert_eq!(s_inv.view(inv).abilities[3].id, AbilityId::TORNADO);
    s_inv
        .hero(inv)
        .cast_on(AbilityId::TORNADO, MID + Vec2::from_ints(220, 0));
    let inv_lifts = record_lifts_for(&mut s_inv, secs(1.5));
    assert!(inv_lifts.contains(&EffectId::INVOKER_TORNADO));
}

#[test]
fn objective_readiness_shrines_outposts_watchers_twin_and_fiends_gates_match_replay() {
    // 1) Shrine of Wisdom: uncharged pre-7:00, charges at 7:00, drains after gather; fogged Dire = None.
    let shrine_pos = map_of(DOTA_ID).shrines[0];
    let (mut srv_s, [rad_s, dire_s]) = TestServer::builder()
        .map(DOTA_ID)
        .no_creeps()
        .rule(|r| r.objectives = ObjectiveSet::of(ObjectiveKind::Shrines))
        .with_spectator()
        .with_replay_parity()
        .seats([
            SeatSpec::radiant(HeroId::AXE).at(shrine_pos + Vec2::from_ints(500, 0)),
            SeatSpec::dire(HeroId::CRYSTAL_MAIDEN),
        ])
        .build();
    let mark_s = srv_s.checkpoint();
    assert_eq!(srv_s.view(rad_s).objective_ready, None);
    let shrine_for = |srv: &TestServer, seat: SeatHandle| {
        srv.view_of(seat)
            .units()
            .find(|u| u.kind == UnitKind::Shrine && u.pos.within(shrine_pos, Fixed::from_int(64)))
            .unwrap()
            .objective_ready
    };
    let uncharged = Some(ObjectiveReadiness {
        radiant: false,
        dire: false,
    });
    let charged = Some(ObjectiveReadiness {
        radiant: true,
        dire: true,
    });
    assert_eq!(shrine_for(&srv_s, rad_s), uncharged);
    assert_eq!(shrine_for(&srv_s, dire_s), None);

    srv_s.set_game_time(419);
    srv_s.wait_until(secs(3.0), "Shrine charges at 7:00", |s| {
        s.view_of(rad_s)
            .units()
            .find(|u| u.kind == UnitKind::Shrine && u.pos.within(shrine_pos, Fixed::from_int(64)))
            .and_then(|u| u.objective_ready)
            == charged
    });
    assert_eq!(shrine_for(&srv_s, dire_s), None);
    assert_eq!(
        srv_s
            .full_view()
            .units()
            .find(|u| u.kind == UnitKind::Shrine && u.pos.within(shrine_pos, Fixed::from_int(64)))
            .unwrap()
            .objective_ready,
        charged
    );
    srv_s.hero(rad_s).at(shrine_pos + Vec2::from_ints(120, 0));
    srv_s.wait_until(secs(5.0), "Radiant gathers Shrine", |s| {
        s.view_of(rad_s)
            .units()
            .find(|u| u.kind == UnitKind::Shrine && u.pos.within(shrine_pos, Fixed::from_int(64)))
            .and_then(|u| u.objective_ready)
            == uncharged
    });
    assert_eq!(shrine_for(&srv_s, dire_s), None);
    srv_s.assert_all_replay_parity_since(mark_s);

    // 2) Outpost readiness: locked pre-horn & while guarded; T2 fall unlocks Dire; capture flips to Radiant.
    let outpost_pos = map_of(DOTA_ID)
        .outposts
        .iter()
        .find(|o| o.home == Team::Radiant)
        .unwrap()
        .at;
    let (mut srv_o, [rad_o, dire_o]) = TestServer::builder()
        .map(DOTA_ID)
        .no_creeps()
        .rule(|r| r.objectives = ObjectiveSet::of(ObjectiveKind::Outposts))
        .with_replay_parity()
        .seats([
            SeatSpec::radiant(HeroId::AXE),
            SeatSpec::dire(HeroId::CRYSTAL_MAIDEN),
        ])
        .build();
    let mark_o = srv_o.checkpoint();
    let outpost_ready = |srv: &TestServer, seat: SeatHandle| {
        srv.view_of(seat)
            .units()
            .find(|u| u.kind == UnitKind::Outpost && u.pos.within(outpost_pos, Fixed::from_int(64)))
            .unwrap()
            .objective_ready
    };
    let locked = Some(ObjectiveReadiness {
        radiant: false,
        dire: false,
    });
    assert_eq!(outpost_ready(&srv_o, rad_o), locked);
    assert_eq!(outpost_ready(&srv_o, dire_o), locked);
    srv_o.start_game();
    assert_eq!(outpost_ready(&srv_o, rad_o), locked);
    let t2_pos = map_of(DOTA_ID)
        .radiant_towers
        .iter()
        .find(|(_, tier, _)| *tier == 2)
        .unwrap()
        .2;
    let t2 = srv_o
        .find_unit(rad_o, |u| {
            u.kind == UnitKind::Tower && u.pos.within(t2_pos, Fixed::from_int(64))
        })
        .unwrap();
    srv_o.hero(rad_o).destroy(t2);
    let dire_open = Some(ObjectiveReadiness {
        radiant: false,
        dire: true,
    });
    srv_o.wait_until(secs(1.0), "Outpost guard drops", |s| {
        s.view_of(dire_o)
            .units()
            .find(|u| u.kind == UnitKind::Outpost && u.pos.within(outpost_pos, Fixed::from_int(64)))
            .and_then(|u| u.objective_ready)
            == dire_open
    });
    assert_eq!(outpost_ready(&srv_o, rad_o), dire_open);
    srv_o.hero(dire_o).at(outpost_pos + Vec2::from_ints(120, 0));
    let dire_outpost = srv_o
        .find_unit(dire_o, |u| {
            u.kind == UnitKind::Outpost && u.pos.within(outpost_pos, Fixed::from_int(64))
        })
        .unwrap();
    srv_o.hero(dire_o).attack(dire_outpost);
    let rad_open = Some(ObjectiveReadiness {
        radiant: true,
        dire: false,
    });
    srv_o.wait_until(secs(8.0), "Dire captures Outpost", |s| {
        s.view_of(rad_o)
            .units()
            .find(|u| u.kind == UnitKind::Outpost && u.pos.within(outpost_pos, Fixed::from_int(64)))
            .and_then(|u| u.objective_ready)
            == rad_open
    });
    assert_eq!(outpost_ready(&srv_o, dire_o), rad_open);
    srv_o.assert_all_replay_parity_since(mark_o);

    // 3) Watcher readiness: redacts in fog, tracks pre-horn, unlit, lit, and LampOff cooldown.
    let watcher_pos = map_of(DOTA_ID).watchers[9];
    let (mut srv_w, [rad_w, dire_w]) = TestServer::builder()
        .map(DOTA_ID)
        .no_creeps()
        .rule(|r| r.objectives = ObjectiveSet::of(ObjectiveKind::Watchers))
        .with_replay_parity()
        .seats([
            SeatSpec::radiant(HeroId::AXE).at(watcher_pos + Vec2::from_ints(120, 0)),
            SeatSpec::dire(HeroId::CRYSTAL_MAIDEN),
        ])
        .build();
    let mark_w = srv_w.checkpoint();
    let watcher_ready = |srv: &TestServer, seat: SeatHandle| {
        srv.view_of(seat)
            .units()
            .find(|u| u.kind == UnitKind::Watcher && u.pos.within(watcher_pos, Fixed::from_int(64)))
            .unwrap()
            .objective_ready
    };
    assert_eq!(watcher_ready(&srv_w, rad_w), locked);
    assert_eq!(watcher_ready(&srv_w, dire_w), None);
    srv_w.start_game();
    let both = Some(ObjectiveReadiness {
        radiant: true,
        dire: true,
    });
    assert_eq!(watcher_ready(&srv_w, rad_w), both);
    assert_eq!(watcher_ready(&srv_w, dire_w), None);
    let rad_watcher = srv_w
        .find_unit(rad_w, |u| {
            u.kind == UnitKind::Watcher && u.pos.within(watcher_pos, Fixed::from_int(64))
        })
        .unwrap();
    srv_w.hero(rad_w).attack(rad_watcher);
    srv_w.wait_until(secs(3.0), "Radiant lights Watcher", |s| {
        s.view_of(rad_w)
            .units()
            .find(|u| u.kind == UnitKind::Watcher && u.pos.within(watcher_pos, Fixed::from_int(64)))
            .and_then(|u| u.objective_ready)
            == dire_open
    });
    assert_eq!(watcher_ready(&srv_w, dire_w), None);
    srv_w
        .hero(dire_w)
        .at(watcher_pos + Vec2::from_ints(-120, 0));
    assert_eq!(watcher_ready(&srv_w, dire_w), dire_open);
    let dire_watcher = srv_w
        .find_unit(dire_w, |u| {
            u.kind == UnitKind::Watcher && u.pos.within(watcher_pos, Fixed::from_int(64))
        })
        .unwrap();
    srv_w.hero(dire_w).attack(dire_watcher);
    srv_w.wait_until(secs(3.0), "Dire extinguishes Watcher", |s| {
        s.view_of(dire_w)
            .units()
            .find(|u| u.kind == UnitKind::Watcher && u.pos.within(watcher_pos, Fixed::from_int(64)))
            .and_then(|u| u.objective_ready)
            == locked
    });
    assert_eq!(watcher_ready(&srv_w, rad_w), locked);
    srv_w.assert_all_replay_parity_since(mark_w);

    // 4) Twin Gate (both true) and Underlord Fiend's Gate (team-only true/false) in views & replay.
    let gate_pos = map_of(DOTA_ID).twin_gates[0].at;
    let (mut srv_g, [ul, dire_g]) = TestServer::builder()
        .map(DOTA_ID)
        .no_creeps()
        .rule(|r| r.objectives = ObjectiveSet::of(ObjectiveKind::TwinGates))
        .with_replay_parity()
        .seats([
            SeatSpec::radiant(HeroId::ABYSSAL_UNDERLORD)
                .at(Vec2::from_ints(7000, 7000))
                .level(7)
                .learn(AbilityId::DARK_PORTAL, 1),
            SeatSpec::dire(HeroId::AXE),
        ])
        .build();
    let mark_g = srv_g.checkpoint();
    for s in [ul, dire_g] {
        assert_eq!(
            srv_g
                .view_of(s)
                .units()
                .find(
                    |u| u.kind == UnitKind::TwinGate && u.pos.within(gate_pos, Fixed::from_int(64))
                )
                .unwrap()
                .objective_ready,
            both
        );
    }
    srv_g.all_vision(true);
    srv_g
        .hero(ul)
        .cast_on(AbilityId::DARK_PORTAL, Vec2::from_ints(9500, 9500))
        .until_cast();
    srv_g.wait_until(secs(3.0), "Fiend's Gate spawns", |s| {
        s.view_of(ul)
            .units()
            .any(|u| u.kind == UnitKind::TwinGate && u.team == Team::Radiant)
    });
    for s in [ul, dire_g] {
        assert_eq!(
            srv_g
                .view_of(s)
                .units()
                .find(|u| u.kind == UnitKind::TwinGate && u.team == Team::Radiant)
                .unwrap()
                .objective_ready,
            rad_open
        );
    }
    srv_g.assert_all_replay_parity_since(mark_g);
}

fn assert_right_clicks(srv: &TestServer, seat: SeatHandle, target: EntityId, expected: Verdict) {
    for order in [
        Order::Attack {
            target: Target::Unit(target),
        },
        Order::Move {
            target: Target::Unit(target),
        },
    ] {
        assert_eq!(
            srv.assert_exact_parity(seat, None, order, false),
            expected,
            "{order:?}"
        );
    }
}

fn dream_coil_leash(srv: &mut TestServer, puck: SeatHandle, victim: SeatHandle, gate: EntityId) {
    let spot = srv.view(victim).pos;
    srv.hero(puck).cast_on(AbilityId::DREAM_COIL, spot);
    srv.wait_until(secs(3.0), "Dream Coil leashes without stun", |s| {
        for order in [
            Order::Attack {
                target: Target::Unit(gate),
            },
            Order::Move {
                target: Target::Unit(gate),
            },
        ] {
            let _ = s.assert_order_parity(victim, None, order);
        }
        let u = s.view(victim);
        u.has_effect(EffectId::DREAM_COIL) && u.statuses.bits & StatusFlags::STUNNED == 0
    });
}

#[test]
fn objectives_click_legality_parity_watcher_outpost_twin_gate_and_fiends_gate() {
    let bkb = item_by_key("item_black_king_bar").unwrap();

    // 1) Watcher clicks through lighting, re-clicking lit, extinguishing (LampOff), silence/root/stun.
    let wat = map_of(DOTA_ID).watchers[4];
    let (mut srv_w, [rad, dire]) = TestServer::builder()
        .map(DOTA_ID)
        .no_creeps()
        .seats([
            SeatSpec::radiant(HeroId::SVEN)
                .at(wat + Vec2::from_ints(120, 0))
                .level(18)
                .max_abilities(),
            SeatSpec::dire(HeroId::PUCK)
                .at(wat + Vec2::from_ints(-120, 0))
                .level(18)
                .max_abilities(),
        ])
        .build();
    srv_w.start_game();
    for s in [rad, dire] {
        srv_w.hero(s).cheat(Cheat::Invulnerable { on: true });
    }
    let w_rad = srv_w
        .find_unit(rad, |u| u.kind == UnitKind::Watcher && u.pos == wat)
        .unwrap();
    let w_rad_id = srv_w.unit_view(w_rad).id;
    assert_right_clicks(&srv_w, rad, w_rad_id, Verdict::Legal);
    srv_w.hero(rad).attack(w_rad);
    srv_w.wait_until(secs(3.0), "Watcher lit for Radiant", |s| {
        s.unit_view(w_rad).lit_for == Some(Team::Radiant)
    });
    assert_right_clicks(&srv_w, rad, w_rad_id, Verdict::Legal);
    srv_w.hero(rad).attack(w_rad);
    srv_w.advance(secs(1.2));
    assert_eq!(srv_w.view(rad).statuses.bits & StatusFlags::CHANNELLING, 0);
    let w_dire = srv_w
        .find_unit(dire, |u| u.kind == UnitKind::Watcher && u.pos == wat)
        .unwrap();
    let w_dire_id = srv_w.unit_view(w_dire).id;
    assert_right_clicks(&srv_w, dire, w_dire_id, Verdict::Legal);
    srv_w.hero(dire).attack(w_dire);
    srv_w.wait_until(secs(3.0), "Watcher put out", |s| {
        let u = s.unit_view(w_dire);
        u.lit_for.is_none() && u.has_effect(EffectId::LAMP_OFF)
    });
    assert_right_clicks(&srv_w, rad, w_rad_id, Verdict::Legal);
    assert_right_clicks(&srv_w, dire, w_dire_id, Verdict::Legal);
    for ctrl in [ControlKind::Silence, ControlKind::Root] {
        srv_w.hero(rad).control(rad, ctrl, secs(3.0));
        assert_right_clicks(&srv_w, rad, w_rad_id, Verdict::Legal);
    }
    srv_w.hero(rad).stun(rad, secs(2.0));
    assert_right_clicks(
        &srv_w,
        rad,
        w_rad_id,
        Verdict::Illegal(RejectReason::Disabled),
    );

    // 2) Outpost clicks while guarded, unlocked after T2 fall, captured by Dire, stunned Radiant.
    let outpost_pos = map_of(DOTA_ID).outposts[0].at;
    let (mut srv_o, [rad_o, dire_o]) = TestServer::builder()
        .map(DOTA_ID)
        .no_creeps()
        .seats([
            SeatSpec::radiant(HeroId::SVEN)
                .at(outpost_pos + Vec2::from_ints(-150, -150))
                .level(18),
            SeatSpec::dire(HeroId::PUCK)
                .at(outpost_pos + Vec2::from_ints(150, 150))
                .level(18),
        ])
        .build();
    srv_o.start_game();
    for s in [rad_o, dire_o] {
        srv_o.hero(s).cheat(Cheat::Invulnerable { on: true });
    }
    let op_dire = srv_o
        .find_unit(dire_o, |u| {
            u.kind == UnitKind::Outpost && u.pos == outpost_pos
        })
        .unwrap();
    let op_rad = srv_o
        .find_unit(rad_o, |u| {
            u.kind == UnitKind::Outpost && u.pos == outpost_pos
        })
        .unwrap();
    let (op_d_id, op_r_id) = (srv_o.unit_view(op_dire).id, srv_o.unit_view(op_rad).id);
    assert!(srv_o.unit_view(op_dire).has_effect(EffectId::CAPTURE_GUARD));
    assert_right_clicks(&srv_o, dire_o, op_d_id, Verdict::Legal);
    srv_o.hero(dire_o).attack(op_dire);
    srv_o.advance(secs(2.0));
    assert_eq!(srv_o.unit_view(op_dire).team, Team::Radiant);
    let mid_t2_pos = map_of(DOTA_ID)
        .radiant_towers
        .iter()
        .find(|(lane, tier, _)| *lane == rules::LANE_MID && *tier == 2)
        .unwrap()
        .2;
    let t2 = srv_o
        .find_unit(dire_o, |u| u.kind == UnitKind::Tower && u.pos == mid_t2_pos)
        .unwrap();
    srv_o.hero(dire_o).destroy(t2);
    srv_o.wait_until(secs(1.0), "CaptureGuard clears", |s| {
        !s.unit_view(op_dire).has_effect(EffectId::CAPTURE_GUARD)
    });
    assert_right_clicks(&srv_o, dire_o, op_d_id, Verdict::Legal);
    srv_o.hero(dire_o).attack(op_dire);
    srv_o.wait_until(secs(8.0), "Dire captures Outpost", |s| {
        s.unit_view(op_dire).team == Team::Dire
    });
    assert_right_clicks(&srv_o, dire_o, op_d_id, Verdict::Legal);
    assert_right_clicks(&srv_o, rad_o, op_r_id, Verdict::Legal);
    srv_o.hero(rad_o).stun(rad_o, secs(2.0));
    assert_right_clicks(
        &srv_o,
        rad_o,
        op_r_id,
        Verdict::Illegal(RejectReason::Disabled),
    );
    assert_right_clicks(&srv_o, dire_o, op_d_id, Verdict::Legal);

    // 3) Twin Gate clicks: mana, silence, root, stun, warp arrival, Dream Coil leash + BKB dormant.
    let gate_from = DOTA_TWIN_GATES[1].at;
    let (mut srv_g, [rad_g, puck_g]) = TestServer::builder()
        .map(DOTA_ID)
        .no_creeps()
        .seats([
            SeatSpec::radiant(HeroId::SVEN)
                .at(gate_from + Vec2::from_ints(0, -170))
                .level(18)
                .max_abilities()
                .item(bkb),
            SeatSpec::dire(HeroId::PUCK)
                .at(gate_from + Vec2::from_ints(300, -170))
                .level(18)
                .max_abilities(),
        ])
        .build();
    srv_g.start_game();
    let gate = srv_g
        .find_unit(rad_g, |u| {
            u.kind == UnitKind::TwinGate && u.pos == gate_from
        })
        .unwrap();
    let gate_id = srv_g.unit_view(gate).id;
    assert_right_clicks(&srv_g, rad_g, gate_id, Verdict::Legal);
    srv_g.hero(rad_g).set_pools(100, 0);
    assert_right_clicks(
        &srv_g,
        rad_g,
        gate_id,
        Verdict::Illegal(RejectReason::NotEnoughMana),
    );
    srv_g.hero(rad_g).refresh_hero(true, true);
    srv_g
        .hero(rad_g)
        .control(rad_g, ControlKind::Silence, secs(3.0));
    assert_right_clicks(&srv_g, rad_g, gate_id, Verdict::Legal);
    srv_g
        .hero(rad_g)
        .control(rad_g, ControlKind::Root, secs(3.0));
    assert_right_clicks(
        &srv_g,
        rad_g,
        gate_id,
        Verdict::Illegal(RejectReason::Disabled),
    );
    srv_g.hero(rad_g).stun(rad_g, secs(1.0));
    assert_right_clicks(
        &srv_g,
        rad_g,
        gate_id,
        Verdict::Illegal(RejectReason::Disabled),
    );
    srv_g.hero(rad_g).clear_modifiers(rad_g);

    // Dream Coil leash refuses Twin Gate; BKB makes leash dormant -> server admits, client Unknown(RootState).
    dream_coil_leash(&mut srv_g, puck_g, rad_g, gate_id);
    assert_right_clicks(
        &srv_g,
        rad_g,
        gate_id,
        Verdict::Illegal(RejectReason::Disabled),
    );
    srv_g.hero(rad_g).use_item(bkb);
    assert!(srv_g.view(rad_g).statuses.bits & StatusFlags::MAGIC_IMMUNE != 0);
    assert!(srv_g.view(rad_g).has_effect(EffectId::DREAM_COIL));
    for order in [
        Order::Attack {
            target: Target::Unit(gate_id),
        },
        Order::Move {
            target: Target::Unit(gate_id),
        },
    ] {
        assert_eq!(
            srv_g.assert_order_parity(rad_g, None, order),
            Verdict::Unknown(UnknownReason::RootState)
        );
    }
    srv_g.hero(rad_g).clear_modifiers(rad_g);
    srv_g.hero(rad_g).refresh_hero(true, true);

    // Full Twin Gate warp lands at north-western exit.
    srv_g.hero(rad_g).attack(gate);
    srv_g.wait_until(secs(6.0), "Hero warps through Twin Gate", |s| {
        s.view(rad_g)
            .pos
            .within(DOTA_TWIN_GATES[0].exit, Fixed::from_int(200))
    });

    // 4) Fiend's Gate: 0-mana ally warp, root/stun/Dream Coil refuse, BKB dormant Unknown(RootState),
    //    courier & enemy follow legally regardless of controls, destroying one endpoint closes both.
    let mid_fg = Vec2::from_ints(9200, 9200);
    let (mut srv_f, [ul, ally, foe]) = TestServer::builder()
        .map(DOTA_ID)
        .no_creeps()
        .seats([
            SeatSpec::radiant(HeroId::ABYSSAL_UNDERLORD)
                .at(mid_fg)
                .level(18)
                .max_abilities(),
            SeatSpec::radiant(HeroId::SVEN)
                .at(mid_fg + Vec2::from_ints(300, 0))
                .level(18)
                .max_abilities()
                .item(bkb),
            SeatSpec::dire(HeroId::PUCK)
                .at(mid_fg + Vec2::from_ints(600, 0))
                .level(18)
                .max_abilities(),
        ])
        .build();
    srv_f.start_game();
    srv_f.hero(ul).cast(AbilityId::DARK_PORTAL).until_cast();
    srv_f.wait_until(secs(3.0), "Fiend's Gate pair opens", |s| {
        s.view_of(ally)
            .units()
            .filter(|u| u.kind == UnitKind::TwinGate && u.team == Team::Radiant)
            .count()
            == 2
    });
    let ally_gates: Vec<EntityId> = srv_f
        .view_of(ally)
        .units()
        .filter(|u| u.kind == UnitKind::TwinGate && u.team == Team::Radiant)
        .map(|u| u.id)
        .collect();
    assert_right_clicks(&srv_f, ally, ally_gates[0], Verdict::Legal);
    srv_f.hero(ally).set_pools(100, 0);
    assert_right_clicks(&srv_f, ally, ally_gates[0], Verdict::Legal);
    srv_f
        .hero(ally)
        .control(ally, ControlKind::Silence, secs(3.0));
    assert_right_clicks(&srv_f, ally, ally_gates[0], Verdict::Legal);
    srv_f.hero(ally).control(ally, ControlKind::Root, secs(3.0));
    assert_right_clicks(
        &srv_f,
        ally,
        ally_gates[0],
        Verdict::Illegal(RejectReason::Disabled),
    );
    srv_f.hero(ally).stun(ally, secs(1.0));
    assert_right_clicks(
        &srv_f,
        ally,
        ally_gates[1],
        Verdict::Illegal(RejectReason::Disabled),
    );
    srv_f.hero(ally).clear_modifiers(ally);
    srv_f.hero(ally).refresh_hero(true, true);

    dream_coil_leash(&mut srv_f, foe, ally, ally_gates[0]);
    assert_right_clicks(
        &srv_f,
        ally,
        ally_gates[0],
        Verdict::Illegal(RejectReason::Disabled),
    );
    srv_f.hero(ally).use_item(bkb);
    for &g in &ally_gates {
        for order in [
            Order::Attack {
                target: Target::Unit(g),
            },
            Order::Move {
                target: Target::Unit(g),
            },
        ] {
            assert_eq!(
                srv_f.assert_order_parity(ally, None, order),
                Verdict::Unknown(UnknownReason::RootState)
            );
        }
    }

    // Courier & enemy hero only follow Fiend's Gate (always Legal).
    let cour = srv_f.courier_unit(ally);
    let cour_id = srv_f.unit_view(cour).id;
    for order in [
        Order::Attack {
            target: Target::Unit(ally_gates[0]),
        },
        Order::Move {
            target: Target::Unit(ally_gates[0]),
        },
    ] {
        assert_eq!(
            srv_f.assert_exact_parity(ally, Some(cour_id), order, false),
            Verdict::Legal
        );
    }
    srv_f.hero(ally).control(cour, ControlKind::Root, secs(3.0));
    for order in [
        Order::Attack {
            target: Target::Unit(ally_gates[0]),
        },
        Order::Move {
            target: Target::Unit(ally_gates[0]),
        },
    ] {
        assert_eq!(
            srv_f.assert_exact_parity(ally, Some(cour_id), order, false),
            Verdict::Legal
        );
    }
    let foe_gates: Vec<EntityId> = srv_f
        .view_of(foe)
        .units()
        .filter(|u| u.kind == UnitKind::TwinGate && u.team == Team::Radiant)
        .map(|u| u.id)
        .collect();
    assert_eq!(foe_gates.len(), 2);
    srv_f.hero(foe).set_pools(100, 0);
    srv_f.hero(foe).control(foe, ControlKind::Root, secs(3.0));
    assert_right_clicks(&srv_f, foe, foe_gates[0], Verdict::Legal);
    srv_f.hero(foe).stun(foe, secs(1.0));
    assert_right_clicks(&srv_f, foe, foe_gates[1], Verdict::Legal);

    // Destroying one endpoint closes both immediately.
    let ul_gate = srv_f
        .find_unit(ul, |u| {
            u.kind == UnitKind::TwinGate && u.team == Team::Radiant
        })
        .unwrap();
    srv_f.hero(ul).destroy(ul_gate);
    for s in [ul, ally, foe] {
        assert!(
            srv_f
                .view_of(s)
                .units()
                .all(|u| !(u.kind == UnitKind::TwinGate && u.team == Team::Radiant))
        );
    }
}

type JumpTold = (
    Option<Vec2>,
    Option<Vec2>,
    RelocationCause,
    Option<Inflictor>,
);

fn jumps_for(srv: &TestServer, seat: SeatHandle) -> Vec<(EntityId, JumpTold)> {
    srv.events_for(seat)
        .raw()
        .iter()
        .map(|ev| &ev.kind)
        .filter_map(|e| match *e {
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

fn wait_jump(srv: &mut TestServer, seat: SeatHandle) {
    srv.wait_until(secs(4.0), "PositionDiscontinuity emitted", |s| {
        !jumps_for(s, seat).is_empty()
    });
}

fn jump_duel(
    heroes: [HeroId; 2],
    apart: i32,
    all_vision: bool,
    replay: bool,
) -> (TestServer, [SeatHandle; 2]) {
    let mut b = TestServer::builder()
        .map(DOTA_ID)
        .preset(RulePreset::SoloMid)
        .no_creeps()
        .all_vision(all_vision)
        .day();
    if replay {
        b = b.with_replay_parity();
    }
    let (mut srv, seats) = b
        .seats([
            SeatSpec::radiant(heroes[0])
                .at(MID)
                .level(18)
                .max_abilities(),
            SeatSpec::dire(heroes[1])
                .at(MID + Vec2::from_ints(apart * 7 / 10, apart * 7 / 10))
                .level(18)
                .max_abilities(),
        ])
        .build();
    srv.clear_events();
    (srv, seats)
}

#[test]
fn position_jumps_blinks_tp_swap_glimpse_placed_fog_replay_and_zero_for_dashes() {
    const DAGGER: Option<Inflictor> = Some(Inflictor::Item(ItemId::BLINK_DAGGER));

    // 1) Blink Dagger (long & short 40-unit hop) emits Blink + ItemUsed.
    let (mut srv, [own, _]) = jump_duel([HeroId::PUDGE, HeroId::AXE], 4000, true, false);
    srv.hero(own).item(ItemId::BLINK_DAGGER);
    srv.clear_events();
    let from = srv.view(own).pos;
    srv.hero(own)
        .use_item_on(ItemId::BLINK_DAGGER, from + Vec2::from_ints(0, 900));
    wait_jump(&mut srv, own);
    let landed = srv.view(own).pos;
    let jumps = jumps_for(&srv, own);
    assert_eq!(jumps.len(), 1);
    assert_eq!(jumps[0].0, srv.view(own).id);
    assert_eq!(
        jumps[0].1,
        (Some(from), Some(landed), RelocationCause::Blink, DAGGER)
    );
    assert!(
        srv.events_for(own)
            .raw()
            .iter()
            .map(|ev| &ev.kind)
            .any(|e| matches!(
                e,
                EventKind::ItemUsed {
                    item: ItemId::BLINK_DAGGER,
                    ..
                }
            ))
    );
    srv.hero(own).refresh();
    srv.clear_events();
    let short_from = srv.view(own).pos;
    srv.hero(own)
        .use_item_on(ItemId::BLINK_DAGGER, short_from + Vec2::from_ints(40, 0));
    wait_jump(&mut srv, own);
    let short_landed = srv.view(own).pos;
    assert_ne!(short_landed, short_from);
    assert_eq!(
        jumps_for(&srv, own)[0].1,
        (
            Some(short_from),
            Some(short_landed),
            RelocationCause::Blink,
            DAGGER
        )
    );

    // 2) Instant ability blinks (AM Blink, PA Phantom Strike, Puck Waning Rift, SK Burrowstrike).
    for (hero, ability, ahead) in [
        (HeroId::ANTIMAGE, AbilityId::ANTIMAGE_BLINK, 700),
        (HeroId::PUCK, AbilityId::WANING_RIFT, 80),
        (HeroId::SAND_KING, AbilityId::BURROWSTRIKE, 350),
    ] {
        let (mut s, [c, _]) = jump_duel([hero, HeroId::AXE], 4000, true, false);
        let f = s.view(c).pos;
        s.hero(c)
            .cast_on(ability, f + Vec2::from_ints(ahead * 7 / 10, ahead * 7 / 10));
        wait_jump(&mut s, c);
        let l = s.view(c).pos;
        assert_ne!(l, f);
        assert_eq!(
            jumps_for(&s, c)[0].1,
            (
                Some(f),
                Some(l),
                RelocationCause::Blink,
                Some(Inflictor::Ability(ability))
            )
        );
    }
    let (mut s_pa, [pa, axe_pa]) =
        jump_duel([HeroId::PHANTOM_ASSASSIN, HeroId::AXE], 900, true, false);
    s_pa.hero(pa).cast_on(AbilityId::PHANTOM_STRIKE, axe_pa);
    wait_jump(&mut s_pa, pa);
    let pa_l = s_pa.view(pa).pos;
    let pa_j: Vec<_> = jumps_for(&s_pa, pa)
        .into_iter()
        .filter(|(e, _)| *e == s_pa.view(pa).id)
        .collect();
    assert_eq!(pa_j.len(), 1);
    assert_eq!(pa_j[0].1.1, Some(pa_l));
    assert_eq!(pa_j[0].1.2, RelocationCause::Blink);
    assert_eq!(
        pa_j[0].1.3,
        Some(Inflictor::Ability(AbilityId::PHANTOM_STRIKE))
    );

    // 3) TP Scroll: no jump while channeling, Teleport jump landing at teleports[0].destination.
    let (mut s_tp, [pudge_tp, _]) = jump_duel([HeroId::PUDGE, HeroId::AXE], 4000, true, false);
    let tp_from = s_tp.view(pudge_tp).pos;
    s_tp.hero(pudge_tp)
        .item(ItemId::TOWN_PORTAL_SCROLL)
        .refresh();
    s_tp.clear_events();
    s_tp.hero(pudge_tp).order(Order::Use {
        slot: ItemSlot::TOWN_PORTAL,
        target: Target::None,
    });
    s_tp.wait_until(secs(1.0), "TP channel starts", |s| {
        !s.view_of(pudge_tp).as_view().teleports.is_empty()
    });
    let dest = s_tp.view_of(pudge_tp).as_view().teleports[0].destination;
    assert!(jumps_for(&s_tp, pudge_tp).is_empty());
    wait_jump(&mut s_tp, pudge_tp);
    let tp_landed = s_tp.view(pudge_tp).pos;
    assert_eq!(tp_landed, dest);
    assert_eq!(
        jumps_for(&s_tp, pudge_tp)[0].1,
        (
            Some(tp_from),
            Some(tp_landed),
            RelocationCause::Teleport,
            Some(Inflictor::Item(ItemId::TOWN_PORTAL_SCROLL))
        )
    );

    // 4) Nether Swap (2 Swap jumps exchanging places), Disruptor Glimpse (Forced), Cheat::Teleport (Placed).
    let (mut s_vs, [vs, axe_vs]) =
        jump_duel([HeroId::VENGEFUL_SPIRIT, HeroId::AXE], 700, true, false);
    s_vs.hero(vs).cast_on(AbilityId::NETHER_SWAP, axe_vs);
    wait_jump(&mut s_vs, vs);
    let sw = jumps_for(&s_vs, vs);
    assert_eq!(sw.len(), 2);
    assert_eq!((sw[0].1.1, sw[1].1.1), (sw[1].1.0, sw[0].1.0));
    for (_, j) in &sw {
        assert_eq!(
            (j.2, j.3),
            (
                RelocationCause::Swap,
                Some(Inflictor::Ability(AbilityId::NETHER_SWAP))
            )
        );
    }

    let (mut s_gl, [dis, axe_gl]) = jump_duel([HeroId::DISRUPTOR, HeroId::AXE], 600, true, false);
    s_gl.hero(axe_gl).move_to(MID + Vec2::from_ints(1500, 0));
    s_gl.advance(secs(3.3));
    s_gl.clear_events();
    s_gl.hero(dis).cast_on(AbilityId::GLIMPSE, axe_gl);
    wait_jump(&mut s_gl, dis);
    let gl_j = jumps_for(&s_gl, dis);
    assert_eq!(gl_j.len(), 1);
    assert_eq!(gl_j[0].1.2, RelocationCause::Forced);
    assert_eq!(gl_j[0].1.3, Some(Inflictor::Ability(AbilityId::GLIMPSE)));
    assert_eq!(jumps_for(&s_gl, axe_gl)[0].1, gl_j[0].1);

    let (mut s_pl, [p_pl, _]) = jump_duel([HeroId::PUDGE, HeroId::AXE], 4000, true, false);
    let pl_from = s_pl.view(p_pl).pos;
    s_pl.hero(p_pl).at(MID + Vec2::from_ints(0, 1200));
    let pl_j = jumps_for(&s_pl, p_pl);
    assert_eq!(pl_j.len(), 1);
    assert_eq!(pl_j[0].1.0, Some(pl_from));
    assert_eq!(pl_j[0].1.2, RelocationCause::Placed);
    assert_eq!(pl_j[0].1.3, None);

    // 5) Fog redaction & replay parity: blink out of sight (Some(from), None), blink into sight (None, Some(to)),
    //    and blink wholly in fog (0 enemy jumps).
    let (mut s_f1, [p_f1, a_f1]) = jump_duel([HeroId::PUDGE, HeroId::AXE], 1400, false, true);
    let mark_f1 = s_f1.checkpoint();
    s_f1.hero(p_f1).item(ItemId::BLINK_DAGGER);
    s_f1.clear_events();
    let start_f1 = s_f1.view(p_f1).pos;
    assert!(s_f1.view_of(a_f1).seat_hero(p_f1).is_some());
    s_f1.hero(p_f1)
        .use_item_on(ItemId::BLINK_DAGGER, start_f1 - Vec2::from_ints(850, 850));
    wait_jump(&mut s_f1, p_f1);
    assert!(s_f1.view_of(a_f1).seat_hero(p_f1).is_none());
    assert_eq!(
        jumps_for(&s_f1, a_f1)[0].1,
        (Some(start_f1), None, RelocationCause::Blink, DAGGER)
    );
    s_f1.clear_events();
    s_f1.hero(p_f1).refresh();
    s_f1.hero(p_f1).use_item_on(ItemId::BLINK_DAGGER, start_f1);
    wait_jump(&mut s_f1, a_f1);
    let arrived = s_f1.view(p_f1).pos;
    assert_eq!(
        jumps_for(&s_f1, a_f1)[0].1,
        (None, Some(arrived), RelocationCause::Blink, DAGGER)
    );
    s_f1.assert_all_replay_parity_since(mark_f1);

    let (mut s_f2, [p_f2, a_f2]) = jump_duel([HeroId::PUDGE, HeroId::AXE], 6000, false, true);
    let mark_f2 = s_f2.checkpoint();
    s_f2.hero(p_f2).item(ItemId::BLINK_DAGGER);
    s_f2.clear_events();
    let start_f2 = s_f2.view(p_f2).pos;
    assert!(s_f2.view_of(a_f2).seat_hero(p_f2).is_none());
    s_f2.hero(p_f2)
        .use_item_on(ItemId::BLINK_DAGGER, start_f2 + Vec2::from_ints(0, 1000));
    wait_jump(&mut s_f2, p_f2);
    assert_eq!(jumps_for(&s_f2, p_f2).len(), 1);
    assert!(jumps_for(&s_f2, a_f2).is_empty());
    s_f2.assert_all_replay_parity_since(mark_f2);

    // 6) Walking, Force Staff, and 10 step-by-step dashes/charges/leaps produce ZERO PositionDiscontinuity.
    let (mut s_walk, [w_p, w_a]) = jump_duel([HeroId::PUDGE, HeroId::AXE], 4000, true, false);
    let w_start = s_walk.view(w_p).pos;
    s_walk
        .hero(w_p)
        .move_to(w_start + Vec2::from_ints(0, -1500));
    s_walk.advance(secs(4.0));
    assert!(
        s_walk.view(w_p).pos.distance_squared(w_start)
            > i64::from(Fixed::from_int(800).to_int().pow(2))
    );
    s_walk.hero(w_a).item(ItemId::FORCE_STAFF);
    let fs_before = s_walk.view(w_a).pos;
    s_walk.hero(w_a).use_item_on(ItemId::FORCE_STAFF, w_a);
    s_walk.advance(secs(1.4));
    assert!(!s_walk.view(w_a).pos.within(fs_before, Fixed::from_int(400)));
    assert!(jumps_for(&s_walk, w_p).is_empty());
    assert!(jumps_for(&s_walk, w_a).is_empty());

    #[derive(Clone, Copy)]
    enum DashAim {
        Foe,
        None,
        Ahead(i32),
    }
    for (hero, ability, aim) in [
        (
            HeroId::SPIRIT_BREAKER,
            AbilityId::CHARGE_OF_DARKNESS,
            DashAim::Foe,
        ),
        (
            HeroId::STORM_SPIRIT,
            AbilityId::BALL_LIGHTNING,
            DashAim::Ahead(1500),
        ),
        (
            HeroId::PRIMAL_BEAST,
            AbilityId::ONSLAUGHT,
            DashAim::Ahead(1000),
        ),
        (HeroId::MORPHLING, AbilityId::WAVEFORM, DashAim::Ahead(900)),
        (
            HeroId::FACELESS_VOID,
            AbilityId::TIME_WALK,
            DashAim::Ahead(600),
        ),
        (HeroId::SLARK, AbilityId::POUNCE, DashAim::None),
        (HeroId::MIRANA, AbilityId::LEAP, DashAim::None),
        (HeroId::MAGNATAUR, AbilityId::SKEWER, DashAim::Ahead(900)),
        (
            HeroId::EARTH_SPIRIT,
            AbilityId::ROLLING_BOULDER,
            DashAim::Ahead(900),
        ),
        (HeroId::TUSK, AbilityId::SNOWBALL, DashAim::Foe),
    ] {
        let (mut sd, [c, d]) = jump_duel([hero, HeroId::AXE], 1300, true, false);
        let st = sd.view(c).pos;
        match aim {
            DashAim::Foe => {
                sd.hero(c).cast_on(ability, d);
            }
            DashAim::None => {
                sd.hero(c).cast(ability);
            }
            DashAim::Ahead(dist) => {
                sd.hero(c)
                    .cast_on(ability, st + Vec2::from_ints(dist * 7 / 10, dist * 7 / 10));
            }
        }
        let mut far = 0i64;
        let t0 = sd.game_time();
        while sd.game_time() - t0 < secs(4.0) {
            sd.advance(ms(100));
            far = far.max(i64::from(st.x.to_int() - sd.view(c).pos.x.to_int()).abs());
        }
        assert!(far > 200, "{hero:?} {ability:?} moved {far}");
        assert!(jumps_for(&sd, c).is_empty(), "{hero:?} {ability:?}");
    }
}

fn summon_arena(hero: HeroId, replay: bool) -> (TestServer, [SeatHandle; 2]) {
    let mut b = TestServer::builder()
        .map(DOTA_ID)
        .no_creeps()
        .all_vision(true)
        .immortal_heroes(true)
        .immortal_structures(true)
        .with_spectator();
    if replay {
        b = b.with_replay_parity();
    }
    let (mut srv, [own, foe]) = b
        .seats([
            SeatSpec::radiant(hero)
                .at(ARENA_WEST)
                .level(30)
                .max_abilities()
                .refresh(),
            SeatSpec::dire(HeroId::AXE).at(ARENA_WEST + Vec2::from_ints(450, 0)),
        ])
        .build();
    srv.hero(own).stun(foe, secs(60.0));
    srv.hero(own).refresh();
    (srv, [own, foe])
}

fn timed_clocks(srv: &TestServer, seat: SeatHandle, ability: AbilityId) -> Vec<(u32, u32)> {
    let mut out = Vec::new();
    for u in srv.view_of(seat).units() {
        for e in &u.effects {
            if e.id == EffectId::TIMED_LIFE && e.inflictor == Some(Inflictor::Ability(ability)) {
                out.push((e.ticks_left.unwrap(), e.ticks_total.unwrap()));
            }
        }
    }
    out
}

fn assert_summon_expiry(
    srv: &mut TestServer,
    own: SeatHandle,
    foe: SeatHandle,
    ability: AbilityId,
    expected_total: u32,
    count: usize,
) {
    srv.wait_until(secs(4.0), "summon TIMED_LIFE appears", |s| {
        !timed_clocks(s, own, ability).is_empty()
    });
    let initial = timed_clocks(srv, own, ability);
    assert_eq!(initial.len(), count);
    for &(left, total) in &initial {
        assert_eq!(total, expected_total);
        assert!(left <= expected_total && left + 3 >= expected_total);
    }
    let enemy_clocks = timed_clocks(srv, foe, ability);
    assert!(!enemy_clocks.is_empty());
    assert!(enemy_clocks.iter().all(|&(_, t)| t == expected_total));

    let ids: Vec<EntityId> = srv
        .view_of(own)
        .units()
        .filter(|u| {
            u.effects.iter().any(|e| {
                e.id == EffectId::TIMED_LIFE && e.inflictor == Some(Inflictor::Ability(ability))
            })
        })
        .map(|u| {
            assert!(!u.is_illusion);
            u.id
        })
        .collect();
    // Still alive 0.5s before expiry, gone right after expiry.
    let dur_secs = f64::from(expected_total) / 30.0;
    srv.advance(secs(dur_secs - 0.5));
    assert_eq!(timed_clocks(srv, own, ability).len(), count);
    srv.wait_until(secs(1.5), "summons expire on schedule", |s| {
        ids.iter().all(|&id| s.view_of(own).unit(id).is_none())
    });
}

type TbImageSheet = Vec<(bool, Vec<(Option<u32>, Option<u32>)>)>;

fn tb_image_sheet(view: &WorldView) -> TbImageSheet {
    let mut rows: Vec<_> = view
        .units
        .iter()
        .filter(|u| u.team == Team::Radiant && u.hero == Some(HeroId::TERRORBLADE))
        .map(|u| {
            let clocks: Vec<_> = u
                .effects
                .iter()
                .filter_map(|e| match e {
                    EffectView {
                        id: EffectId::ILLUSION | EffectId::TIMED_LIFE,
                        ticks_left,
                        ticks_total,
                        ..
                    } => Some((*ticks_left, *ticks_total)),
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
fn summon_lifetimes_permanent_companions_and_illusion_disclosure_match_replay() {
    // 1) Tempest Double (24s = 720t), Primal Split (3 spirits, 24s, returns original),
    //    Mass Serpent Ward (10 wards, 45s = 1350t), Leviathan's Catch fish (30s = 900t).
    let (mut s_aw, [aw, foe_aw]) = summon_arena(HeroId::ARC_WARDEN, false);
    let aw_at = s_aw.view(aw).pos + Vec2::from_ints(200, 0);
    s_aw.hero(aw).cast_on(AbilityId::TEMPEST_DOUBLE, aw_at);
    assert_summon_expiry(&mut s_aw, aw, foe_aw, AbilityId::TEMPEST_DOUBLE, 720, 1);

    let (mut s_bm, [bm, foe_bm]) = summon_arena(HeroId::BREWMASTER, false);
    let orig_bm = s_bm.view(bm).id;
    s_bm.hero(bm).cast(AbilityId::PRIMAL_SPLIT);
    assert_summon_expiry(&mut s_bm, bm, foe_bm, AbilityId::PRIMAL_SPLIT, 720, 3);
    assert_eq!(s_bm.view(bm).id, orig_bm);

    let (mut s_ss, [ss, foe_ss]) = summon_arena(HeroId::SHADOW_SHAMAN, false);
    let ss_at = s_ss.view(ss).pos + Vec2::from_ints(200, 0);
    s_ss.hero(ss).cast_on(AbilityId::MASS_SERPENT_WARD, ss_at);
    assert_summon_expiry(
        &mut s_ss,
        ss,
        foe_ss,
        AbilityId::MASS_SERPENT_WARD,
        1350,
        10,
    );

    let (mut s_th, [th, foe_th]) = summon_arena(HeroId::TIDEHUNTER, false);
    let foe_id = s_th.entity_of(th, foe_th).unwrap();
    let away = ARENA_WEST - Vec2::from_ints(600, 0);
    s_th.step_seat_orders(&[
        (
            th,
            bota_client_core::IssuedOrder::hero(Order::Cheat {
                cheat: Cheat::Destroy {
                    target: Target::Unit(foe_id),
                },
            }),
        ),
        (
            th,
            bota_client_core::IssuedOrder::hero(Order::Cheat {
                cheat: Cheat::Teleport { at: away },
            }),
        ),
    ]);
    assert_summon_expiry(&mut s_th, th, foe_th, AbilityId::LEVIATHANS_CATCH, 900, 1);

    // 2) Spirit Bear (1), Visage Familiars (2), Meepo clones (4): no TIMED_LIFE, !is_illusion.
    for (hero, ability, kind, expected) in [
        (
            HeroId::LONE_DRUID,
            Some(AbilityId::SPIRIT_BEAR),
            UnitKind::CreepHero,
            1,
        ),
        (
            HeroId::VISAGE,
            Some(AbilityId::SUMMON_FAMILIARS),
            UnitKind::CreepHero,
            2,
        ),
        (HeroId::MEEPO, None, UnitKind::Hero, 4),
    ] {
        let (mut s, [own, _]) = summon_arena(hero, false);
        let orig = s.view(own).id;
        if let Some(ab) = ability {
            s.hero(own).cast(ab);
        }
        s.wait_until(secs(3.0), "companions spawn", |srv| {
            srv.view_of(own)
                .units()
                .filter(|u| {
                    u.team == Team::Radiant
                        && u.kind == kind
                        && u.id != orig
                        && u.owner == Some(SlotId(own.index() as u8))
                })
                .count()
                == expected
        });
        for u in s.view_of(own).units().filter(|u| {
            u.team == Team::Radiant
                && u.kind == kind
                && u.id != orig
                && u.owner == Some(SlotId(own.index() as u8))
        }) {
            assert!(!u.is_illusion);
            assert!(!u.has_effect(EffectId::TIMED_LIFE));
        }
    }

    // 3) Terrorblade Conjure Image (public illusion, 34s = 1020t) + Manta (hidden from enemy) + replay parity.
    let (mut s_tb, [tb, foe_tb]) = summon_arena(HeroId::TERRORBLADE, true);
    let mark_tb = s_tb.checkpoint();
    s_tb.hero(tb).cast(AbilityId::CONJURE_IMAGE);
    s_tb.wait_until(secs(2.0), "Conjure Image spawns", |s| {
        tb_image_sheet(s.view_of(tb).as_view()).len() == 2
    });
    let own_ci = tb_image_sheet(s_tb.view_of(tb).as_view());
    assert_eq!(own_ci[0], (false, vec![]));
    assert!(own_ci[1].0 && own_ci[1].1[0].1 == Some(1020));
    assert_eq!(
        tb_image_sheet(s_tb.view_of(foe_tb).as_view()),
        vec![(false, vec![]), (true, vec![(None, None)])]
    );
    s_tb.hero(tb).item(ItemId::MANTA);
    s_tb.hero(tb).use_item(ItemId::MANTA);
    s_tb.wait_until(secs(2.0), "Manta illusions spawn", |s| {
        tb_image_sheet(s.view_of(tb).as_view()).len() == 4
    });
    let own_all = tb_image_sheet(s_tb.view_of(tb).as_view());
    assert_eq!(own_all.len(), 4);
    assert_eq!(own_all.iter().filter(|(ill, _)| *ill).count(), 3);
    assert_eq!(
        tb_image_sheet(s_tb.view_of(foe_tb).as_view()),
        vec![
            (false, vec![]),
            (false, vec![]),
            (false, vec![]),
            (true, vec![(None, None)])
        ]
    );
    s_tb.assert_all_replay_parity_since(mark_tb);
}

/// S09-34: Single valid `<= MAX_PAYLOAD_LEN` Snapshot carrying `skipped_ticks` respects `MAX_DECODED_BYTES`.
#[test]
fn snapshot_skipped_ticks_respects_max_decoded_bytes_cap() {
    use bota_proto::EventKind;
    use bota_proto::HeroId;
    use bota_proto::MAX_DECODED_BYTES;
    use bota_proto::MAX_PAYLOAD_LEN;
    use bota_proto::ServerMsg;
    use bota_proto::SkippedTick;
    use bota_proto::SlotId;
    use bota_proto::decode_payload;
    use bota_proto::encode_frame_to_vec;
    use bota_testkit::TestServer;

    let (s, [axe, _lion]) = TestServer::arena_duel_held(HeroId::AXE, HeroId::LION, 250);
    let mut view = (*s.view_of(axe)).clone();
    view.skipped_ticks.clear();
    let per_tick = 1_045_000;
    let payload_events = vec![EventKind::BoughtBack { slot: SlotId(0) }; per_tick];
    view.skipped_ticks = vec![
        SkippedTick {
            tick: view.tick.saturating_sub(2),
            events: payload_events.clone(),
        },
        SkippedTick {
            tick: view.tick.saturating_sub(1),
            events: payload_events,
        },
    ];
    let frame = encode_frame_to_vec(&ServerMsg::Snapshot { view }).expect("encode snapshot");
    let wire = &frame[4..];
    assert!(wire.len() <= MAX_PAYLOAD_LEN);
    if let Ok(ServerMsg::Snapshot { view: decoded }) = decode_payload::<ServerMsg>(wire) {
        let live_bytes: usize = decoded
            .skipped_ticks
            .iter()
            .map(|st| st.events.len() * std::mem::size_of::<EventKind>())
            .sum();
        assert!(
            live_bytes <= MAX_DECODED_BYTES,
            "decoded {live_bytes} live bytes > MAX_DECODED_BYTES ({MAX_DECODED_BYTES})"
        );
    }
}
