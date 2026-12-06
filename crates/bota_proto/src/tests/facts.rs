//! Effective controls, barriers and position jumps keep their wire shape.
use super::fixtures::hero_unit;
use crate::*;

fn id(idx: u32) -> EntityId {
    EntityId { idx, generation: 1 }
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
    reader.push(&bytes);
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
    reader.push(&bytes);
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
fn activity_and_alternate_actions_roundtrip_and_keep_their_wire_positions() {
    let mut unit = hero_unit();
    unit.activity = ActivityView {
        modifiers: ActivityFlags {
            bits: ActivityFlags::HASTE | ActivityFlags::INJURED | ActivityFlags::FLYING,
        },
        rate_bp: 18_500,
    };
    unit.abilities[0].visible = false;
    unit.abilities[0].enabled = Some(true);
    unit.abilities[0].alternate_action = Some(AlternateAction::Fountain);
    unit.items[0]
        .as_mut()
        .expect("fixture item")
        .alternate_action = Some(AlternateAction::SwitchMode);
    assert_eq!(roundtrip(&unit), Some(unit));

    for (tag, action) in [
        (0, AlternateAction::NoneTarget),
        (1, AlternateAction::SelfUnit),
        (2, AlternateAction::SelfPosition),
        (3, AlternateAction::Fountain),
        (4, AlternateAction::ToggleAuto),
        (5, AlternateAction::SwitchMode),
    ] {
        assert_eq!(postcard::to_allocvec(&action).unwrap(), [tag], "{action:?}");
    }
    assert_eq!(
        (ActivityFlags::HASTE
            | ActivityFlags::INJURED
            | ActivityFlags::RUN_FAST
            | ActivityFlags::WALK
            | ActivityFlags::FLYING)
            & !ActivityFlags::KNOWN,
        0
    );
}

#[test]
fn objective_readiness_and_deny_eligibility_roundtrip_visit_ids_and_keep_wire_tags() {
    let mut unit = hero_unit();
    unit.objective_ready = Some(ObjectiveReadiness {
        radiant: true,
        dire: false,
    });
    unit.deny = Some(DenyEligibility::Only(vec![id(9), id(3)]));
    assert_eq!(roundtrip(&unit), Some(unit.clone()));
    assert!(unit.objective_ready.unwrap().for_team(Team::Radiant));
    assert!(!unit.objective_ready.unwrap().for_team(Team::Dire));
    assert!(!unit.objective_ready.unwrap().for_team(Team::Neutral));
    assert!(unit.deny.as_ref().unwrap().permits(id(9)));
    assert!(!unit.deny.as_ref().unwrap().permits(id(4)));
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
        view.units[0].deny,
        Some(DenyEligibility::Only(vec![id(3), id(9)]))
    );
}
