//! Map geometry for converting between world positions and lane coordinates.
#![expect(
    clippy::float_arithmetic,
    reason = "lane progress, polyline distances, and interpolation operate in world-unit floats"
)]

use dotaoss_core::{MapDef, lane_polyline, rules};
use dotaoss_proto::{Fixed, Team, Vec2};

/// The three standard lanes ordered to match [`rules::LANE_MID`], [`rules::LANE_TOP`], and
/// [`rules::LANE_BOT`].
pub const LANES: [u8; 3] = [rules::LANE_MID, rules::LANE_TOP, rules::LANE_BOT];

/// Projection of a map position onto one lane polyline.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LaneProgress {
    /// Normalized progress along the lane in `[0.0, 1.0]` from `perspective`'s base toward the
    /// opposing base.
    pub amount: f64,
    /// Perpendicular Euclidean distance in world units from the position to the lane polyline.
    pub distance: f64,
}

/// Projects `pos` onto `lane` (`LANE_MID`, `LANE_TOP`, or `LANE_BOT`) from `perspective`'s side
/// (`0.0` at `perspective`'s base, `1.0` at the opposing base). Returns `None` if `lane` does not
/// exist on `map`.
#[must_use]
pub fn lane_progress(map: &MapDef, lane: u8, pos: Vec2, perspective: Team) -> Option<LaneProgress> {
    if lane >= map.lanes {
        return None;
    }
    let line = lane_polyline(map, lane);
    let (raw_amount, dist_sq) = along_polyline(&line, pos);
    let amount = orient(raw_amount, perspective);
    Some(LaneProgress {
        amount,
        distance: dist_sq.sqrt(),
    })
}

/// Finds the closest valid lane on `map` to `pos`, returning `(lane_id, LaneProgress)` oriented
/// from `perspective`'s base.
#[must_use]
pub fn nearest_lane(map: &MapDef, pos: Vec2, perspective: Team) -> Option<(u8, LaneProgress)> {
    let mut best: Option<(u8, f64, f64)> = None;
    for lane in 0..map.lanes {
        let line = lane_polyline(map, lane);
        let (raw_amount, dist_sq) = along_polyline(&line, pos);
        let closer = best.is_none_or(|(best_lane, _, best_sq)| {
            dist_sq
                .total_cmp(&best_sq)
                .then(lane.cmp(&best_lane))
                .is_lt()
        });
        if closer {
            best = Some((lane, raw_amount, dist_sq));
        }
    }
    best.map(|(lane, raw_amount, dist_sq)| {
        (
            lane,
            LaneProgress {
                amount: orient(raw_amount, perspective),
                distance: dist_sq.sqrt(),
            },
        )
    })
}

/// World position at normalized `amount` (`[0.0, 1.0]`, clamped) along `lane` from `perspective`'s
/// base toward the opposing base. Returns `None` if `lane` does not exist on `map`.
#[must_use]
pub fn lane_location(map: &MapDef, lane: u8, amount: f64, perspective: Team) -> Option<Vec2> {
    if lane >= map.lanes {
        return None;
    }
    let clamped = if amount < 1.0 { amount.max(0.0) } else { 1.0 };
    let line = lane_polyline(map, lane);
    let progress = orient(clamped, perspective);
    Some(position_along_polyline(
        &line,
        polyline_length(&line) * progress,
        segment_distance,
    ))
}

fn orient(raw_amount: f64, perspective: Team) -> f64 {
    if perspective == Team::Dire {
        1.0 - raw_amount
    } else {
        raw_amount
    }
}

fn fixed_f64(value: Fixed) -> f64 {
    f64::from(value.raw) / 65_536.0
}

fn point(pos: Vec2) -> [f64; 2] {
    [fixed_f64(pos.x), fixed_f64(pos.y)]
}

fn segment_distance(a: Vec2, b: Vec2) -> f64 {
    let pa = point(a);
    let pb = point(b);
    (pb[0] - pa[0]).hypot(pb[1] - pa[1])
}

fn polyline_length(line: &[Vec2]) -> f64 {
    line.windows(2)
        .map(|pair| segment_distance(pair[0], pair[1]))
        .sum()
}

/// Walk a lane using the caller's distance units. Workshop measures segment lengths
/// on the protocol grid while map queries use continuous world distances.
pub fn position_along_polyline(
    line: &[Vec2],
    mut remaining: f64,
    distance: impl Fn(Vec2, Vec2) -> f64,
) -> Vec2 {
    for pair in line.windows(2) {
        let len = distance(pair[0], pair[1]);
        if remaining <= len && len > 0.0 {
            let frac = remaining.max(0.0) / len;
            return interpolate(pair[0], pair[1], frac);
        }
        remaining -= len;
    }
    line.last().copied().unwrap_or(Vec2::ZERO)
}

fn interpolate(a: Vec2, b: Vec2, fraction: f64) -> Vec2 {
    let component = |a: i32, b: i32| Fixed {
        raw: (f64::from(a) + (f64::from(b) - f64::from(a)) * fraction).round_ties_even() as i32,
    };
    Vec2 {
        x: component(a.x.raw, b.x.raw),
        y: component(a.y.raw, b.y.raw),
    }
}

/// Normalized progress along `line` of its nearest point to `pos` and the squared world-unit
/// distance to that point.
pub fn along_polyline(line: &[Vec2], pos: Vec2) -> (f64, f64) {
    along_point(line, point(pos))
}

/// Project a point that may lie outside the coordinate range of the map.
pub fn along_point(line: &[Vec2], p: [f64; 2]) -> (f64, f64) {
    let mut total = 0.0;
    let mut nearest = (f64::MAX, 0.0);
    for segment in line.windows(2) {
        let a = point(segment[0]);
        let b = point(segment[1]);
        let dx = b[0] - a[0];
        let dy = b[1] - a[1];
        let sq = dx * dx + dy * dy;
        let len = sq.sqrt();
        let frac = if sq == 0.0 {
            0.0
        } else {
            ((p[0] - a[0]) * dx + (p[1] - a[1]) * dy) / sq
        }
        .clamp(0.0, 1.0);
        let rx = p[0] - a[0] - dx * frac;
        let ry = p[1] - a[1] - dy * frac;
        let dist_sq = rx * rx + ry * ry;
        if dist_sq < nearest.0 {
            nearest = (dist_sq, total + len * frac);
        }
        total += len;
    }
    (if total > 0.0 { nearest.1 / total } else { 0.0 }, nearest.0)
}
