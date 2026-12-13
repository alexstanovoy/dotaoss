use super::*;
use crate::session::tests::unit_row;
use dotaoss_proto::{AbilityId, Fixed, ForcedPhase, ForcedView, UnitKind, Vec2};

fn view(tick: u32, pos: [i32; 2], facing: u16, height: i32) -> WorldView {
    let mut unit = unit_row(1, UnitKind::Hero, 600);
    unit.pos = Vec2::from_ints(pos[0], pos[1]);
    unit.facing = Angle { brads: facing };
    unit.forced = Some(ForcedView {
        ability: AbilityId::MEAT_HOOK,
        phase: ForcedPhase::Airborne,
        height: Fixed::from_int(height),
        inflictor: Some(dotaoss_proto::Inflictor::Ability(AbilityId::MEAT_HOOK)),
    });
    WorldView {
        tick,
        units: vec![unit],
        ..Default::default()
    }
}

#[test]
fn steady_motion_interpolates_positions_and_height_at_both_ends_and_midpoint() {
    let previous = view(1, [100, 200], 0, 0);
    let current = view(2, [140, 160], 0, 40);
    for (alpha, pos, height) in [
        (0.0, [100.0, 200.0], 0.0_f32),
        (0.5, [120.0, 180.0], 20.0),
        (1.0, [140.0, 160.0], 40.0),
    ] {
        let frame = FrameInterpolator::new(Some(&previous), &current, alpha);
        let unit = frame.unit(current.units[0].id).unwrap();
        assert_eq!(unit.pos, pos);
        assert_eq!(unit.height.to_bits(), height.to_bits());
        assert_eq!(frame.units().len(), 1);
        assert_eq!(frame.units().next(), Some(unit));
    }
}

#[test]
fn facing_takes_the_short_arc_across_zero_in_both_directions() {
    let before_zero = view(1, [100, 200], u16::MAX, 0);
    let at_zero = view(2, [100, 200], 0, 0);
    let facing = |previous, current| {
        FrameInterpolator::new(Some(previous), current, 0.5)
            .units()
            .next()
            .unwrap()
            .facing
    };
    let half_brad = std::f32::consts::TAU / 131_072.0;
    assert!((facing(&before_zero, &at_zero) - (std::f32::consts::TAU - half_brad)).abs() < 1e-6);
    assert!((facing(&at_zero, &before_zero) + half_brad).abs() < 1e-6);
}

#[test]
fn displacements_beyond_the_jump_distance_snap_position_and_height() {
    let previous = view(1, [0, 0], 0, 0);
    let limit = INSTANT_MOVE_DISTANCE as i32;
    let on_limit = view(2, [limit, 0], 0, 60);
    let beyond_limit = view(2, [limit + 1, 0], 0, 60);
    let at = |current| {
        FrameInterpolator::new(Some(&previous), current, 0.5)
            .units()
            .next()
            .unwrap()
    };
    assert_eq!(at(&on_limit).pos, [limit as f32 / 2.0, 0.0]);
    let jumped = at(&beyond_limit);
    assert_eq!(jumped.pos, [(limit + 1) as f32, 0.0]);
    assert_eq!(jumped.height.to_bits(), 60.0_f32.to_bits());
}

#[test]
fn out_of_range_and_non_finite_fractions_select_finite_endpoints() {
    let previous = view(1, [100, 200], 0, 0);
    let current = view(2, [140, 160], 0, 0);
    for (alpha, pos) in [
        (f32::NAN, [100.0, 200.0]),
        (f32::NEG_INFINITY, [100.0, 200.0]),
        (-1.0, [100.0, 200.0]),
        (f32::INFINITY, [140.0, 160.0]),
        (2.0, [140.0, 160.0]),
    ] {
        let unit = FrameInterpolator::new(Some(&previous), &current, alpha)
            .units()
            .next()
            .unwrap();
        assert_eq!(unit.pos, pos);
        assert!(unit.facing.is_finite() && unit.height.is_finite());
    }
}

#[test]
fn a_new_generation_uses_its_current_transform_and_the_old_handle_disappears() {
    let previous = view(1, [100, 200], 0, 0);
    let old = previous.units[0].id;
    let mut current = view(2, [140, 160], 16384, 40);
    current.units[0].id.generation += 1;
    let unit = &current.units[0];
    for before in [None, Some(&previous)] {
        let frame = FrameInterpolator::new(before, &current, 0.0);
        assert_eq!(frame.unit(old), None);
        assert_eq!(
            frame.unit(unit.id),
            Some(InterpolatedUnit {
                unit,
                pos: [140.0, 160.0],
                facing: std::f32::consts::FRAC_PI_2,
                height: 40.0,
            })
        );
    }
}

#[cfg(feature = "ui")]
#[test]
fn ui_bodies_use_the_same_transforms_at_render_fractions() {
    let previous = view(1, [100, 200], u16::MAX, 10);
    let current = view(2, [140, 160], 0, 40);
    for alpha in [0.0, 0.5, 1.0] {
        let frame = FrameInterpolator::new(Some(&previous), &current, alpha);
        let unit = frame.units().next().unwrap();
        let ui = crate::ui::bodies(&current, Some(&previous), alpha);
        assert_eq!(ui[0].unit.id, unit.unit.id);
        assert_eq!([ui[0].x, ui[0].y], unit.pos);
        assert_eq!(ui[0].facing.to_bits(), unit.facing.to_bits());
        assert_eq!(ui[0].height.to_bits(), unit.height.to_bits());
    }
}
