//! `UnitView::objective_ready` (V7): objective readiness for Shrines of Wisdom, Outposts,
//! Watchers, Twin Gates, and Fiend's Gates in live views, fog redaction, and team replays.

use bota_core::{DOTA_ID, OBJECTIVES_OPEN_AFTER_HORN, SHRINE_FIRST_AFTER_HORN, map_of};
use bota_proto::{
    AbilitySlot, Cheat, HeroId, ObjectiveKind, ObjectiveReadiness, ObjectiveSet, Order,
    ReplayRecord, ServerMsg, Target, Team, UnitKind, UnitView, Vec2,
};
use bota_replay::project::TeamProjector;
use bota_server::game::{Entity, wire_id};

use crate::harness::{ContractHarness, config_for, pick};

fn objectives_arena(heroes: [HeroId; 2], objectives: ObjectiveSet) -> ContractHarness {
    let picks = vec![
        pick(0, Team::Radiant, heroes[0]),
        pick(1, Team::Dire, heroes[1]),
    ];
    let mut cfg = config_for(DOTA_ID, picks, true);
    cfg.rules.objectives = objectives;
    cfg.rules.wave_lanes = bota_proto::LaneSet { bits: 0 };
    ContractHarness::new_recorded(cfg)
}

fn pos_of(h: &ContractHarness, entity: Entity) -> Vec2 {
    h.local.world().transform.get(entity).expect("pos").pos
}

fn find_objective(h: &ContractHarness, kind: UnitKind, near: Vec2) -> Entity {
    h.local
        .world()
        .entities
        .iter()
        .find(|&e| {
            h.local.world().kind.get(e) == Some(&kind)
                && h.local
                    .world()
                    .transform
                    .get(e)
                    .is_some_and(|at| at.pos.within(near, bota_proto::Fixed::from_int(64)))
        })
        .expect("objective at map position")
}

fn unit_of(h: &ContractHarness, seat: usize, entity: Entity) -> Option<&UnitView> {
    h.seat_view(seat).unit(h.handle_of(seat, entity)?)
}

fn projected_at_tick(
    records: &[ReplayRecord],
    team: Team,
    tick: Option<u32>,
    kind: UnitKind,
    near: Vec2,
) -> Option<UnitView> {
    let mut projector = TeamProjector::new(team);
    let mut found = None;
    for record in records {
        if let Some(ServerMsg::Snapshot { view }) = projector.project_record(record)
            && tick.is_none_or(|wanted| view.tick == wanted)
        {
            found = view
                .units
                .into_iter()
                .find(|u| u.kind == kind && u.pos.within(near, bota_proto::Fixed::from_int(64)));
        }
    }
    found
}

#[test]
fn shrine_readiness_tracks_seven_minute_charge_and_gathering_in_views_and_replay() {
    let mut h = objectives_arena(
        [HeroId::AXE, HeroId::CRYSTAL_MAIDEN],
        ObjectiveSet::of(ObjectiveKind::Shrines),
    );
    let shrine_pos = map_of(DOTA_ID).shrines[0];
    let shrine = find_objective(&h, UnitKind::Shrine, shrine_pos);

    // Non-objectives never carry objective_ready.
    let hero0 = h.local.hero_of(0).unwrap();
    assert_eq!(unit_of(&h, 0, hero0).unwrap().objective_ready, None);

    // Move Radiant within vision of the Shrine (outside gather radius) while Dire stays in fog.
    h.cheat(
        0,
        Cheat::Teleport {
            at: shrine_pos + Vec2::from_ints(500, 0),
        },
    );
    h.step_idle(1);

    // Before 7:00: observed Radiant sees uncharged; fogged Dire sees None.
    let uncharged = Some(ObjectiveReadiness {
        radiant: false,
        dire: false,
    });
    assert_eq!(unit_of(&h, 0, shrine).unwrap().objective_ready, uncharged);
    assert_eq!(unit_of(&h, 1, shrine).unwrap().objective_ready, None);

    // Advance to 7:00 so the Shrine charges.
    let due = h.local.world().schedule().horn + SHRINE_FIRST_AFTER_HORN;
    let tick = h.local.world().tick;
    h.local.world_mut().clock_shift.game = due - tick - 1;
    h.step_idle(2);
    let charged_tick = h.local.tick();

    let charged = Some(ObjectiveReadiness {
        radiant: true,
        dire: true,
    });
    assert_eq!(unit_of(&h, 0, shrine).unwrap().objective_ready, charged);
    assert_eq!(unit_of(&h, 1, shrine).unwrap().objective_ready, None);
    assert_eq!(
        h.spectator
            .current()
            .unwrap()
            .unit(wire_id(shrine))
            .unwrap()
            .objective_ready,
        charged
    );

    // Teleport Radiant hero into the Shrine and gather it (3 seconds).
    h.cheat(
        0,
        Cheat::Teleport {
            at: shrine_pos + Vec2::from_ints(120, 0),
        },
    );
    h.step_idle(bota_core::SHRINE_COUNTDOWN_TICKS + 5);

    assert_eq!(unit_of(&h, 0, shrine).unwrap().objective_ready, uncharged);
    assert_eq!(unit_of(&h, 1, shrine).unwrap().objective_ready, None);

    let records = h.local.take_records();
    for (team, expected_charged, expected_after) in [
        (Team::Radiant, charged, uncharged),
        (Team::Dire, None, None),
    ] {
        let proj_charged = projected_at_tick(
            &records,
            team,
            Some(charged_tick),
            UnitKind::Shrine,
            shrine_pos,
        )
        .unwrap();
        assert_eq!(
            proj_charged.objective_ready, expected_charged,
            "{team:?} charged"
        );
        let proj_after =
            projected_at_tick(&records, team, None, UnitKind::Shrine, shrine_pos).unwrap();
        assert_eq!(
            proj_after.objective_ready, expected_after,
            "{team:?} gathered"
        );
    }
}

#[test]
fn outpost_readiness_tracks_horn_capture_guard_and_capture_in_views_and_replay() {
    let mut h = objectives_arena(
        [HeroId::AXE, HeroId::CRYSTAL_MAIDEN],
        ObjectiveSet::of(ObjectiveKind::Outposts),
    );
    let radiant_outpost_def = map_of(DOTA_ID)
        .outposts
        .iter()
        .find(|o| o.home == Team::Radiant)
        .expect("Radiant outpost");
    let outpost_pos = radiant_outpost_def.at;
    let outpost = find_objective(&h, UnitKind::Outpost, outpost_pos);

    let locked = Some(ObjectiveReadiness {
        radiant: false,
        dire: false,
    });
    // Pre-horn and guarded -> neither side can capture.
    assert_eq!(unit_of(&h, 0, outpost).unwrap().objective_ready, locked);
    assert_eq!(unit_of(&h, 1, outpost).unwrap().objective_ready, locked);

    // Past the horn, still guarded while all Radiant T2 towers stand.
    let open_at = h.local.world().schedule().horn + OBJECTIVES_OPEN_AFTER_HORN;
    let tick = h.local.world().tick;
    h.local.world_mut().clock_shift.game = open_at - tick;
    h.step_idle(2);
    assert_eq!(unit_of(&h, 0, outpost).unwrap().objective_ready, locked);
    assert_eq!(unit_of(&h, 1, outpost).unwrap().objective_ready, locked);

    // Destroy one Radiant T2 tower so CaptureGuard drops.
    let t2 = h
        .local
        .world()
        .entities
        .iter()
        .find(|&e| {
            h.local.world().kind.get(e) == Some(&UnitKind::Tower)
                && h.local.world().team.get(e) == Some(&Team::Radiant)
                && h.local.world().tier.get(e).map(|t| t.0) == Some(2)
        })
        .expect("Radiant T2 tower");
    h.local.world_mut().health.insert(
        t2,
        bota_server::game::Health {
            hp: bota_proto::Fixed::ZERO,
        },
    );
    h.step_idle(2);

    let dire_may_capture = Some(ObjectiveReadiness {
        radiant: false,
        dire: true,
    });
    assert_eq!(
        unit_of(&h, 0, outpost).unwrap().objective_ready,
        dire_may_capture
    );
    assert_eq!(
        unit_of(&h, 1, outpost).unwrap().objective_ready,
        dire_may_capture
    );

    // Dire captures Radiant's Outpost -> readiness flips so Radiant may recapture.
    h.cheat(
        1,
        Cheat::Teleport {
            at: outpost_pos + Vec2::from_ints(120, 0),
        },
    );
    h.step_idle(2);
    let dire_outpost_id = h.handle_of(1, outpost).unwrap();
    h.step_orders(&[(
        1,
        None,
        Order::Attack {
            target: Target::Unit(dire_outpost_id),
        },
    )]);
    h.step_idle(bota_core::CAPTURE_TICKS + 20);

    let radiant_may_capture = Some(ObjectiveReadiness {
        radiant: true,
        dire: false,
    });
    assert_eq!(
        unit_of(&h, 0, outpost).unwrap().objective_ready,
        radiant_may_capture
    );
    assert_eq!(
        unit_of(&h, 1, outpost).unwrap().objective_ready,
        radiant_may_capture
    );

    let records = h.local.take_records();
    for team in [Team::Radiant, Team::Dire] {
        let proj = projected_at_tick(&records, team, None, UnitKind::Outpost, outpost_pos).unwrap();
        assert_eq!(proj.objective_ready, radiant_may_capture, "{team:?}");
    }
}

#[test]
fn watcher_readiness_redacts_in_fog_and_tracks_lit_and_lamp_off_in_views_and_replay() {
    let mut h = objectives_arena(
        [HeroId::AXE, HeroId::CRYSTAL_MAIDEN],
        ObjectiveSet::of(ObjectiveKind::Watchers),
    );
    let watcher_pos = map_of(DOTA_ID).watchers[9];
    let watcher = find_objective(&h, UnitKind::Watcher, watcher_pos);

    // Teleport Radiant next to the Watcher; keep Dire far away in its fountain (no vision).
    h.cheat(
        0,
        Cheat::Teleport {
            at: watcher_pos + Vec2::from_ints(120, 0),
        },
    );
    h.step_idle(2);

    // Pre-horn: Radiant sees locked (false/false); fogged Dire sees None.
    assert_eq!(
        unit_of(&h, 0, watcher).unwrap().objective_ready,
        Some(ObjectiveReadiness {
            radiant: false,
            dire: false,
        })
    );
    assert_eq!(unit_of(&h, 1, watcher).unwrap().objective_ready, None);

    // Advance past horn: Radiant sees both ready (unlit); fogged Dire still sees None.
    let open_at = h.local.world().schedule().horn + OBJECTIVES_OPEN_AFTER_HORN;
    let tick = h.local.world().tick;
    h.local.world_mut().clock_shift.game = open_at - tick;
    h.step_idle(2);
    assert_eq!(
        unit_of(&h, 0, watcher).unwrap().objective_ready,
        Some(ObjectiveReadiness {
            radiant: true,
            dire: true,
        })
    );
    assert_eq!(unit_of(&h, 1, watcher).unwrap().objective_ready, None);

    // Radiant lights the Watcher.
    let rad_watcher = h.handle_of(0, watcher).unwrap();
    h.step_orders(&[(
        0,
        None,
        Order::Attack {
            target: Target::Unit(rad_watcher),
        },
    )]);
    h.step_idle(bota_core::LAMP_CHANNEL_TICKS + 15);
    let lit_fogged_tick = h.local.tick();

    let lit_for_radiant = Some(ObjectiveReadiness {
        radiant: false,
        dire: true,
    });
    assert_eq!(
        unit_of(&h, 0, watcher).unwrap().objective_ready,
        lit_for_radiant
    );
    assert_eq!(
        unit_of(&h, 1, watcher).unwrap().objective_ready,
        None,
        "fogged Dire must not learn that Radiant lit the Watcher"
    );

    // Dire walks into sight of the Watcher -> now sees lit_for_radiant.
    h.cheat(
        1,
        Cheat::Teleport {
            at: watcher_pos + Vec2::from_ints(-120, 0),
        },
    );
    h.step_idle(2);
    assert_eq!(
        unit_of(&h, 1, watcher).unwrap().objective_ready,
        lit_for_radiant
    );

    // Dire deactivates the Watcher (puts it into LampOff cooldown).
    let dire_watcher = h.handle_of(1, watcher).unwrap();
    h.step_orders(&[(
        1,
        None,
        Order::Attack {
            target: Target::Unit(dire_watcher),
        },
    )]);
    h.step_idle(bota_core::LAMP_CHANNEL_TICKS + 15);

    let put_out = Some(ObjectiveReadiness {
        radiant: false,
        dire: false,
    });
    assert_eq!(unit_of(&h, 0, watcher).unwrap().objective_ready, put_out);
    assert_eq!(unit_of(&h, 1, watcher).unwrap().objective_ready, put_out);

    let records = h.local.take_records();
    assert_eq!(
        projected_at_tick(
            &records,
            Team::Dire,
            Some(lit_fogged_tick),
            UnitKind::Watcher,
            watcher_pos
        )
        .unwrap()
        .objective_ready,
        None,
        "fogged Dire replay must also redact objective_ready"
    );
    assert_eq!(
        projected_at_tick(
            &records,
            Team::Radiant,
            Some(lit_fogged_tick),
            UnitKind::Watcher,
            watcher_pos
        )
        .unwrap()
        .objective_ready,
        lit_for_radiant
    );
    for team in [Team::Radiant, Team::Dire] {
        let proj = projected_at_tick(&records, team, None, UnitKind::Watcher, watcher_pos).unwrap();
        assert_eq!(proj.objective_ready, put_out, "{team:?}");
    }
}

#[test]
fn twin_gate_and_fiends_gate_readiness_match_in_views_and_replay() {
    let mut h = objectives_arena(
        [HeroId::ABYSSAL_UNDERLORD, HeroId::AXE],
        ObjectiveSet::of(ObjectiveKind::TwinGates),
    );
    let gate_pos = map_of(DOTA_ID).twin_gates[0].at;
    let gate = find_objective(&h, UnitKind::TwinGate, gate_pos);
    let both_ready = Some(ObjectiveReadiness {
        radiant: true,
        dire: true,
    });
    assert_eq!(unit_of(&h, 0, gate).unwrap().objective_ready, both_ready);
    assert_eq!(unit_of(&h, 1, gate).unwrap().objective_ready, both_ready);

    // Underlord levels up and opens a Fiend's Gate (team-only TwinGate pair).
    h.cheat(0, Cheat::AllVision { on: true });
    h.cheat(0, Cheat::Levels { count: 6 });
    let spot = Vec2::from_ints(7000, 7000);
    h.cheat(0, Cheat::Teleport { at: spot });
    h.learn_slots(0, &[3]);
    h.step_idle(2);
    let portal_dest = Vec2::from_ints(9500, 9500);
    h.step_orders(&[(
        0,
        None,
        Order::Cast {
            slot: AbilitySlot(3),
            target: Target::Pos(portal_dest),
        },
    )]);
    h.step_idle(30);

    let fiends_gate = h
        .local
        .world()
        .entities
        .iter()
        .find(|&e| {
            h.local.world().kind.get(e) == Some(&UnitKind::TwinGate)
                && h.local.world().team.get(e) == Some(&Team::Radiant)
        })
        .expect("Underlord Fiend's Gate endpoint");
    let fg_pos = pos_of(&h, fiends_gate);
    let radiant_only = Some(ObjectiveReadiness {
        radiant: true,
        dire: false,
    });
    assert_eq!(
        unit_of(&h, 0, fiends_gate).unwrap().objective_ready,
        radiant_only
    );
    assert_eq!(
        unit_of(&h, 1, fiends_gate).unwrap().objective_ready,
        radiant_only
    );

    let records = h.local.take_records();
    for team in [Team::Radiant, Team::Dire] {
        let map_gate =
            projected_at_tick(&records, team, None, UnitKind::TwinGate, gate_pos).unwrap();
        assert_eq!(map_gate.objective_ready, both_ready, "{team:?}");
        let fg = projected_at_tick(&records, team, None, UnitKind::TwinGate, fg_pos).unwrap();
        assert_eq!(fg.objective_ready, radiant_only, "{team:?}");
    }
}
