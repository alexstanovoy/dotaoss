//! Effective controls, barriers and position jumps keep their wire shape.
use super::fixtures::hero_unit;
use crate::*;

fn id(idx: u32) -> EntityId {
    EntityId::new(idx, 1)
}

fn barrier(kind: BarrierKind, remaining: u32) -> BarrierView {
    BarrierView {
        kind,
        remaining,
        maximum: remaining + 100,
        effect: Some(EffectId::RUNE_SHIELD),
        inflictor: Some(Inflictor::Item(ItemId::BLINK_DAGGER)),
    }
}

fn jump(from: Option<Vec2>, to: Option<Vec2>) -> EventKind {
    EventKind::PositionDiscontinuity {
        entity: id(7),
        from,
        to,
        cause: RelocationCause::Blink,
        inflictor: Some(Inflictor::Item(ItemId::BLINK_DAGGER)),
    }
}

fn roundtrip<T: serde::Serialize + for<'de> serde::Deserialize<'de>>(value: &T) -> Option<T> {
    let bytes = encode_frame_to_vec(value).expect("a fact encodes");
    let mut reader = FrameReader::new();
    reader.push(&bytes).expect("push");
    reader.next_message::<T>().expect("a fact decodes")
}

#[test]
fn a_unit_roundtrips_its_barriers_and_its_effects_controls() {
    let mut unit = hero_unit();
    unit.barriers = vec![
        barrier(BarrierKind::Physical, 300),
        barrier(BarrierKind::Magical, 200),
        BarrierView {
            effect: None,
            ..barrier(BarrierKind::All, 500)
        },
    ];
    unit.effects[0].effective_controls = StatusFlags::STUNNED | StatusFlags::MUTED;
    assert_eq!(roundtrip(&unit), Some(unit));
}

#[test]
fn a_units_barriers_are_bounded_before_they_are_decoded() {
    let mut unit = hero_unit();
    unit.barriers = vec![barrier(BarrierKind::All, 1); limits::MAX_BARRIERS_PER_UNIT];
    assert_eq!(roundtrip(&unit), Some(unit.clone()));
    unit.barriers.push(barrier(BarrierKind::All, 1));
    let bytes = encode_frame_to_vec(&unit).expect("a unit encodes");
    let mut reader = FrameReader::new();
    reader.push(&bytes).expect("push");
    assert_eq!(
        reader.next_message::<UnitView>(),
        Err(CodecError::Malformed)
    );
}

#[test]
fn a_position_jump_roundtrips_with_either_end_withheld() {
    let (from, to) = (Vec2::from_ints(100, 200), Vec2::from_ints(900, 200));
    for event in [
        jump(Some(from), Some(to)),
        jump(Some(from), None),
        jump(None, Some(to)),
    ] {
        assert_eq!(roundtrip(&event), Some(event));
    }
}

#[test]
fn a_position_jump_names_its_unit_for_translation_and_no_other_handle() {
    let mut event = jump(Some(Vec2::ZERO), None);
    let mut seen = Vec::new();
    event.visit_ids(&mut |entity| seen.push(*entity));
    assert_eq!(seen, [id(7)]);
}

#[test]
fn the_causes_of_a_jump_keep_their_wire_positions() {
    for (tag, cause) in [
        (0, RelocationCause::Blink),
        (1, RelocationCause::Teleport),
        (2, RelocationCause::Swap),
        (3, RelocationCause::Forced),
        (4, RelocationCause::Placed),
    ] {
        assert_eq!(postcard::to_allocvec(&cause).unwrap(), [tag], "{cause:?}");
    }
    for (tag, kind) in [
        (0, BarrierKind::Physical),
        (1, BarrierKind::Magical),
        (2, BarrierKind::All),
    ] {
        assert_eq!(postcard::to_allocvec(&kind).unwrap(), [tag], "{kind:?}");
    }
}

#[test]
fn the_controls_an_effect_can_hold_are_bits_the_unit_statuses_know() {
    assert_eq!(StatusFlags::CONTROLS & !StatusFlags::KNOWN, 0);
    assert_eq!(StatusFlags::CONTROLS.count_ones(), 10);
}

#[test]
fn activity_and_moving_flags_roundtrip() {
    let mut unit = hero_unit();
    unit.activity = ActivityView {
        modifiers: ActivityFlags {
            bits: ActivityFlags::HASTE
                | ActivityFlags::INJURED
                | ActivityFlags::FLYING
                | ActivityFlags::MOVING,
        },
        rate_bp: 18_500,
    };
    unit.abilities[0].set_enabled(Some(true));
    assert_eq!(roundtrip(&unit), Some(unit));

    assert_eq!(
        (ActivityFlags::HASTE
            | ActivityFlags::INJURED
            | ActivityFlags::RUN_FAST
            | ActivityFlags::WALK
            | ActivityFlags::FLYING
            | ActivityFlags::MOVING)
            & !ActivityFlags::KNOWN,
        0
    );
    assert_eq!(StatusFlags::NO_HEALTH_BAR & !StatusFlags::KNOWN, 0);
}

#[test]
fn objective_readiness_and_deny_eligibility_roundtrip_visit_ids_and_keep_wire_tags() {
    let mut unit = hero_unit();
    unit.objective_ready = Some(ObjectiveReadiness {
        radiant: true,
        dire: false,
    });
    unit.set_deny(Some(DenyEligibility::Only(vec![id(9), id(3)])));
    assert_eq!(roundtrip(&unit), Some(unit.clone()));
    assert!(unit.objective_ready.unwrap().for_team(Team::Radiant));
    assert!(!unit.objective_ready.unwrap().for_team(Team::Dire));
    assert!(!unit.objective_ready.unwrap().for_team(Team::Neutral));
    assert!(unit.deny().unwrap().permits(id(9)));
    assert!(!unit.deny().unwrap().permits(id(4)));
    assert!(DenyEligibility::AnyAlly.permits(id(4)));

    assert_eq!(
        postcard::to_allocvec(&DenyEligibility::AnyAlly).unwrap(),
        [0]
    );
    assert_eq!(
        postcard::to_allocvec(&DenyEligibility::Only(Vec::new())).unwrap(),
        [1, 0]
    );

    let mut view = super::fixtures::empty_world_view();
    view.units.push(unit);
    let mut visited = Vec::new();
    view.visit_ids(&mut |entity| visited.push(*entity));
    assert!(visited.contains(&id(9)));
    assert!(visited.contains(&id(3)));
    view.canonicalize_after_rename();
    assert_eq!(
        view.units[0].deny(),
        Some(&DenyEligibility::Only(vec![id(3), id(9)]))
    );
}

#[test]
fn map_rule_sources_forced_inflictor_and_proc_roundtrip_and_visit_ids() {
    for (tag, rule) in [
        (0, MapRuleSource::FountainAura),
        (1, MapRuleSource::TowerGuard),
        (2, MapRuleSource::BackdoorProtection),
        (3, MapRuleSource::Fortified),
        (4, MapRuleSource::OutpostGuard),
    ] {
        assert_eq!(postcard::to_allocvec(&rule).unwrap(), [tag], "{rule:?}");
        let inf = Inflictor::MapRule(rule);
        assert_eq!(roundtrip(&inf), Some(inf));
    }

    let forced = ForcedView {
        phase: ForcedPhase::Pushed,
        height: Fixed::ZERO,
        inflictor: Some(Inflictor::Item(ItemId::FORCE_STAFF)),
    };
    assert_eq!(roundtrip(&forced), Some(forced));

    let mut proc_ev = EventKind::Proc {
        inflictor: Inflictor::Item(ItemId::MAELSTROM),
        carrier: Some(id(7)),
        target: Some(id(12)),
    };
    assert_eq!(roundtrip(&proc_ev), Some(proc_ev.clone()));
    let mut visited = Vec::new();
    proc_ev.visit_ids(&mut |e| visited.push(*e));
    assert_eq!(visited, [id(7), id(12)]);
}

#[test]
fn later_facts_roundtrip_declare_audience_visit_ids_and_canonicalize() {
    let channel = LaterFact::ChannelTotal {
        unit: id(9),
        total: Ticks::new(150),
        resisted_by: None,
    };
    let resisted = LaterFact::ChannelTotal {
        unit: id(12),
        total: Ticks::new(60),
        resisted_by: Some(id(15)),
    };
    let aoe = LaterFact::AoeBonus {
        unit: id(4),
        team: Team::Dire,
        units: Fixed::from_ratio(151, 2),
        pct: 15,
    };
    let extra_tp = LaterFact::ExtraTeleport(TeleportView {
        slot: SlotId::of::<1>(),
        team: Team::Dire,
        building: id(22),
        destination: Vec2::from_ints(1200, 3400),
        ticks_left: Ticks::new(40),
        ticks_total: Ticks::new(90),
    });
    assert_eq!(LaterFact::Reserved.audience(), LaterFactAudience::Drop);
    assert_eq!(channel.audience(), LaterFactAudience::Units(id(9), None));
    assert_eq!(
        resisted.audience(),
        LaterFactAudience::Units(id(12), Some(id(15)))
    );
    assert_eq!(aoe.audience(), LaterFactAudience::Team(Team::Dire));
    assert_eq!(extra_tp.audience(), LaterFactAudience::SpectatorOnly);
    assert_eq!(roundtrip(&channel), Some(channel.clone()));
    assert_eq!(roundtrip(&resisted), Some(resisted.clone()));
    assert_eq!(roundtrip(&aoe), Some(aoe.clone()));
    assert_eq!(roundtrip(&extra_tp), Some(extra_tp.clone()));

    let mut view = super::fixtures::empty_world_view();
    view.later = vec![extra_tp, aoe.clone(), resisted, channel];
    let mut visited = Vec::new();
    view.visit_ids(&mut |e| {
        visited.push(*e);
        *e = EntityId::new(e.index() + 100, 0);
    });
    assert_eq!(visited, [id(22), id(4), id(12), id(15), id(9)]);
    view.canonicalize_after_rename();
    assert_eq!(
        view.later,
        vec![
            LaterFact::ChannelTotal {
                unit: EntityId::new(109, 0),
                total: Ticks::new(150),
                resisted_by: None,
            },
            LaterFact::ChannelTotal {
                unit: EntityId::new(112, 0),
                total: Ticks::new(60),
                resisted_by: Some(EntityId::new(115, 0)),
            },
            LaterFact::AoeBonus {
                unit: EntityId::new(104, 0),
                team: Team::Dire,
                units: Fixed::from_ratio(151, 2),
                pct: 15,
            },
            LaterFact::ExtraTeleport(TeleportView {
                slot: SlotId::of::<1>(),
                team: Team::Dire,
                building: EntityId::new(122, 0),
                destination: Vec2::from_ints(1200, 3400),
                ticks_left: Ticks::new(40),
                ticks_total: Ticks::new(90),
            }),
        ]
    );
}
