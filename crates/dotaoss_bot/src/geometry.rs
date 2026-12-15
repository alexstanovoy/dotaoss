//! Bounded circle and segment projection queries over visible positions and their linear predictions.

#![expect(
    clippy::float_arithmetic,
    reason = "circle intersection candidates and line projections use finite binary64 coordinates"
)]

use std::cmp::Ordering;

use crate::VelocityEstimate;
use dotaoss_proto::{Fixed, UnitKind, UnitView, Vec2};

pub fn fixed_f64(value: Fixed) -> f64 {
    f64::from(value.raw) / 65536.0
}

/// A position in the protocol's plane (the script's coordinates shifted by the map origin). Predictions and
/// search results are not bounded by the protocol's fixed-point range: Dota 7.42a answers for places far off its map.
pub type Point = [f64; 2];

pub fn point(value: Vec2) -> Point {
    [fixed_f64(value.x), fixed_f64(value.y)]
}

/// The point on the protocol's 1/65536 grid nearest `value`, or none where a coordinate is not finite.
fn snap(value: Point) -> Option<Point> {
    let component = |number: f64| {
        let snapped = (number * 65536.0).round_ties_even() / 65536.0;
        snapped.is_finite().then_some(snapped)
    };
    Some([component(value[0])?, component(value[1])?])
}

/// Where Dota 7.42a puts a unit `delay` seconds on: `position + velocity * delay`, in the plane and bounded by
/// nothing. A prediction far off the map is a point like any other, a negative delay looks back, and a delay that is
/// not finite gives coordinates that are not (a unit with no observed motion has zero velocity, so its coordinates are
/// not numbers then).
pub fn extrapolated(position: Vec2, velocity: Option<VelocityEstimate>, delay: f64) -> Point {
    let per_second = |delta: dotaoss_proto::Fixed, ticks: u32| {
        fixed_f64(delta) * f64::from(dotaoss_core::rules::TICKS_PER_SECOND) / f64::from(ticks)
    };
    let [x, y] = match velocity.filter(|estimate| estimate.elapsed_ticks > 0) {
        Some(estimate) => [
            per_second(estimate.delta.x, estimate.elapsed_ticks),
            per_second(estimate.delta.y, estimate.elapsed_ticks),
        ],
        None => [0.0; 2],
    };
    let position = point(position);
    [position[0] + x * delay, position[1] + y * delay]
}

fn squared(a: Point, b: Point) -> f64 {
    let dx = a[0] - b[0];
    let dy = a[1] - b[1];
    dx * dx + dy * dy
}

fn intersections(a: Point, ar: f64, b: Point, br: f64) -> Option<[Point; 2]> {
    let distance = squared(a, b).sqrt();
    if distance == 0.0 || distance > ar + br || distance < (ar - br).abs() {
        return None;
    }
    let along = (ar * ar - br * br + distance * distance) / (2.0 * distance);
    let height = (ar * ar - along * along).max(0.0).sqrt();
    let direction = [(b[0] - a[0]) / distance, (b[1] - a[1]) / distance];
    let middle = [a[0] + along * direction[0], a[1] + along * direction[1]];
    Some([
        [
            middle[0] - height * direction[1],
            middle[1] + height * direction[0],
        ],
        [
            middle[0] + height * direction[1],
            middle[1] - height * direction[0],
        ],
    ])
}

struct CircleSearch<'a> {
    origin: Point,
    range: f64,
    radius: f64,
    units: &'a [Point],
    best: (Point, usize),
}

impl CircleSearch<'_> {
    fn consider<E>(
        &mut self,
        candidate: Point,
        charge: &mut impl FnMut(u64) -> Result<(), E>,
    ) -> Result<(), E> {
        charge(1)?;
        let Some(candidate) = snap(candidate) else {
            return Ok(());
        };
        if squared(self.origin, candidate) > self.range * self.range {
            return Ok(());
        }
        // Only reachable candidates scan targets, and that scan is paid before it runs.
        charge(self.units.len() as u64)?;
        let count = self
            .units
            .iter()
            .filter(|&&unit| squared(unit, candidate) <= self.radius * self.radius)
            .count();
        let (best, best_count) = self.best;
        if count > best_count
            || (count == best_count
                && (candidate[0], candidate[1])
                    .partial_cmp(&(best[0], best[1]))
                    .is_some_and(Ordering::is_lt))
        {
            self.best = (candidate, count);
        }
        Ok(())
    }
}

fn best_circle<E>(
    origin: Point,
    range: f64,
    radius: f64,
    units: &[Point],
    charge: &mut impl FnMut(u64) -> Result<(), E>,
) -> Result<(Point, usize), E> {
    let mut search = CircleSearch {
        origin,
        range,
        radius,
        units,
        best: (origin, 0),
    };
    search.consider(origin, charge)?;
    for (index, &unit) in units.iter().enumerate() {
        // Fixed-size intersection arithmetic is independent of the following containment scans.
        charge(8)?;
        let center = unit;
        search.consider(center, charge)?;
        let distance = squared(origin, center).sqrt();
        if distance > 0.0 {
            let ratio = (range / distance).min(1.0);
            search.consider(
                [
                    origin[0] + (center[0] - origin[0]) * ratio,
                    origin[1] + (center[1] - origin[1]) * ratio,
                ],
                charge,
            )?;
        }
        if let Some(points) = intersections(origin, range, center, radius) {
            for point in points {
                search.consider(point, charge)?;
            }
        }
        for &other in &units[..index] {
            charge(8)?;
            if let Some(points) = intersections(center, radius, other, radius) {
                for point in points {
                    search.consider(point, charge)?;
                }
            }
        }
    }
    Ok(search.best)
}

/// A bounded area search over a filtered snapshot. Only eligible visible units contribute.
pub struct AoeQuery {
    pub origin: Point,
    pub range: f64,
    pub radius: f64,
    pub delay: f64,
    pub health: i64,
    pub enemies: bool,
    pub heroes: bool,
    pub include_self: bool,
}

impl AoeQuery {
    pub fn best<E>(
        &self,
        snapshot: &crate::memory::Snapshot,
        unit: &UnitView,
        mut charge: impl FnMut(u64) -> Result<(), E>,
    ) -> Result<(Point, usize), E> {
        let Self {
            origin: base,
            range,
            radius,
            delay,
            health,
            enemies,
            heroes,
            include_self,
        } = *self;
        let mut points = Vec::with_capacity(snapshot.units.len());
        for known in &snapshot.units {
            let other = &known.unit;
            let kind = if heroes {
                other.kind == UnitKind::Hero
            } else {
                dotaoss_core::kind_def(other.kind).creep
            };
            if !known.visible
                || (!include_self && other.id == unit.id)
                || other.hp <= 0
                || (other.team != unit.team) != enemies
                || !kind
                || (health > 0 && i64::from(other.hp) > health)
            {
                continue;
            }
            let position = extrapolated(known.last_visible.1, known.velocity, delay);
            let reach = range + radius;
            if squared(base, position) <= reach * reach {
                points.push(position);
            }
        }
        best_circle(base, range, radius, &points, &mut charge)
    }
}

pub fn distance_squared(a: Vec2, b: Vec2) -> i128 {
    let x = i128::from(a.x.raw) - i128::from(b.x.raw);
    let y = i128::from(a.y.raw) - i128::from(b.y.raw);
    x * x + y * y
}
