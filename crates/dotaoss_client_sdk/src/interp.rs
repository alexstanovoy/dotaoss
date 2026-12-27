//! Drawn unit transforms between snapshots. Queries allocate no memory.

use dotaoss_proto::{Angle, EntityId, UnitView, WorldView};

/// A received move larger than this is a position discontinuity, not a run segment.
/// Front ends use the same cutoff when snapping between snapshots.
pub const INSTANT_MOVE_DISTANCE: u32 = 450;

/// One unit's transform for the render frame.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct InterpolatedUnit<'a> {
    pub unit: &'a UnitView,
    pub pos: [f32; 2],
    /// Radians counter-clockwise from world X, following the shortest turn.
    pub facing: f32,
    /// Forced elevation above the ordinary model.
    pub height: f32,
}

/// Samples units from the current snapshot at a fraction of the way from the previous one.
/// New units use their current transform. Moves longer than [`INSTANT_MOVE_DISTANCE`]
/// snap position and height to the current snapshot, while facing follows the shortest arc.
#[derive(Clone, Copy, Debug)]
pub struct FrameInterpolator<'a> {
    previous: Option<&'a WorldView>,
    current: &'a WorldView,
    alpha: f32,
}

impl<'a> FrameInterpolator<'a> {
    /// Clamps the fraction to 0–1. NaN uses 0, and infinities use their nearest endpoint.
    pub fn new(previous: Option<&'a WorldView>, current: &'a WorldView, alpha: f32) -> Self {
        Self {
            previous,
            current,
            alpha: if alpha.is_nan() {
                0.0
            } else {
                alpha.clamp(0.0, 1.0)
            },
        }
    }

    /// The drawn transform for a unit's full entity handle in the current snapshot.
    pub fn unit(&self, id: EntityId) -> Option<InterpolatedUnit<'a>> {
        let unit = self.current.unit(id)?;
        Some(sample(self.previous, unit, self.alpha))
    }

    /// Drawn transforms in the current snapshot's unit order.
    pub fn units(&self) -> impl ExactSizeIterator<Item = InterpolatedUnit<'a>> + use<'a> {
        units_at(self.previous, self.current, self.alpha)
    }
}

pub(crate) fn units_at<'a>(
    previous: Option<&WorldView>,
    current: &'a WorldView,
    alpha: f32,
) -> impl ExactSizeIterator<Item = InterpolatedUnit<'a>> {
    current
        .units
        .iter()
        .map(move |unit| sample(previous, unit, alpha))
}

#[expect(
    clippy::float_arithmetic,
    reason = "render-frame transform interpolation, never feeds simulation"
)]
fn sample<'a>(
    previous: Option<&WorldView>,
    unit: &'a UnitView,
    alpha: f32,
) -> InterpolatedUnit<'a> {
    let to = [unit.pos.x.to_f32(), unit.pos.y.to_f32()];
    let height = unit.forced.map_or(0.0, |forced| forced.height.to_f32());
    let Some(old) = previous.and_then(|view| view.unit(unit.id)) else {
        return InterpolatedUnit {
            unit,
            pos: to,
            facing: radians(unit.facing),
            height,
        };
    };
    let from = [old.pos.x.to_f32(), old.pos.y.to_f32()];
    let (pos, jumped) = between(from, to, alpha);
    let old_height = old.forced.map_or(0.0, |forced| forced.height.to_f32());
    InterpolatedUnit {
        unit,
        pos,
        facing: shortest_turn(old.facing, unit.facing, alpha),
        height: if jumped {
            height
        } else {
            old_height + (height - old_height) * alpha.clamp(0.0, 1.0)
        },
    }
}

/// Radians of a wire angle.
#[expect(
    clippy::float_arithmetic,
    reason = "render-frame transform interpolation, never feeds simulation"
)]
pub fn radians(angle: Angle) -> f32 {
    f32::from(angle.brads) / 65536.0 * std::f32::consts::TAU
}

#[expect(
    clippy::float_arithmetic,
    reason = "render-frame transform interpolation, never feeds simulation"
)]
fn shortest_turn(from: Angle, to: Angle, alpha: f32) -> f32 {
    let delta = to.brads.wrapping_sub(from.brads) as i16;
    radians(from) + f32::from(delta) / 65536.0 * std::f32::consts::TAU * alpha
}

#[expect(
    clippy::float_arithmetic,
    reason = "render-frame transform interpolation, never feeds simulation"
)]
pub(crate) fn between(from: [f32; 2], to: [f32; 2], alpha: f32) -> ([f32; 2], bool) {
    let jump = INSTANT_MOVE_DISTANCE as f32;
    let (dx, dy) = (to[0] - from[0], to[1] - from[1]);
    if dx * dx + dy * dy > jump * jump {
        (to, true)
    } else {
        ([from[0] + dx * alpha, from[1] + dy * alpha], false)
    }
}

#[cfg(test)]
mod tests;
