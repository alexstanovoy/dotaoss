//! Lane geometry and lane fronts derived from the client's own observations, never hidden units.
#![expect(
    clippy::float_arithmetic,
    reason = "the API returns normalized geometry of the configured lane"
)]

use bota_proto::{Team, UnitKind, Vec2};
use crate::{geometry::point, memory::Snapshot};

pub fn distance(a: Vec2, b: Vec2) -> f64 {
    bota_core::isqrt64(a.distance_squared(b)) as f64 / 65536.0
}

pub fn lane_length(line: &[Vec2]) -> f64 {
    line.windows(2)
        .map(|points| distance(points[0], points[1]))
        .sum()
}

pub fn lane_position(line: &[Vec2], mut remaining: f64) -> Vec2 {
    for points in line.windows(2) {
        let length = distance(points[0], points[1]);
        if remaining <= length && length > 0.0 {
            return interpolate(points[0], points[1], remaining.max(0.0) / length);
        }
        remaining -= length;
    }
    line.last().copied().unwrap_or(Vec2::ZERO)
}

fn interpolate(a: Vec2, b: Vec2, fraction: f64) -> Vec2 {
    let component = |a: i32, b: i32| bota_proto::Fixed {
        raw: (f64::from(a) + (f64::from(b) - f64::from(a)) * fraction).round_ties_even() as i32,
    };
    Vec2 {
        x: component(a.x.raw, b.x.raw),
        y: component(a.y.raw, b.y.raw),
    }
}

pub struct Front {
    pub amount: f64,
    pub line: Vec<Vec2>,
    pub uncached: Option<usize>,
}

pub fn cached_front<E>(
    mut charge: impl FnMut(u64) -> Result<(), E>,
    snapshot: &Snapshot,
    team: Team,
    lane: u8,
    ignore_towers: bool,
    position: bool,
    cached_cost: u64,
) -> Result<Front, E> {
    let viewer = snapshot.team;
    let index =
        6 * usize::from(team == Team::Dire) + 2 * usize::from(lane) + usize::from(ignore_towers);
    if let Some(value) = snapshot.lane_fronts.get().get(index).copied().flatten() {
        charge(if position { 128 } else { cached_cost })?;
        let line = if position {
            bota_core::lane_polyline(snapshot.map, lane)
        } else {
            Vec::new()
        };
        return Ok(Front {
            amount: value,
            line,
            uncached: None,
        });
    }
    let wave_lanes = snapshot.rules().wave_lanes;
    let other_lanes = [
        bota_core::rules::LANE_MID,
        bota_core::rules::LANE_TOP,
        bota_core::rules::LANE_BOT,
    ]
    .into_iter()
    .filter(|&other| wave_lanes.has_lane(lane) && wave_lanes.has_lane(other) && other != lane);
    charge(128 * (1 + other_lanes.clone().count() as u64))?;
    let line = bota_core::lane_polyline(snapshot.map, lane);
    let other_lines: Vec<_> = other_lanes
        .map(|other| (other, bota_core::lane_polyline(snapshot.map, other)))
        .collect();
    let towers = if team == Team::Radiant {
        snapshot.map.radiant_towers
    } else {
        snapshot.map.dire_towers
    };
    let line_segments = line.len().saturating_sub(1);
    let total_segments = line_segments
        + other_lines
            .iter()
            .map(|(_, line)| line.len().saturating_sub(1))
            .sum::<usize>();
    let mut matching_creeps = 0usize;
    let mut matching_towers = 0usize;
    let has_wave_lane = snapshot.rules().wave_lanes.has_lane(lane);
    for known in &snapshot.units {
        let unit = &known.unit;
        if !known.visible || unit.hp <= 0 || unit.team != team {
            continue;
        }
        if has_wave_lane && bota_core::kind_def(unit.kind).lane_creep {
            matching_creeps += 1;
        } else if !ignore_towers && unit.kind == UnitKind::Tower {
            matching_towers += 1;
        }
    }
    let work = work(
        line_segments,
        total_segments,
        snapshot.units.len(),
        matching_creeps,
        matching_towers,
        towers.len(),
    );
    charge(work)?;
    let value = extreme(
        snapshot,
        viewer,
        team,
        lane,
        ignore_towers,
        (&line, &other_lines),
        towers,
    );

    Ok(Front {
        amount: value,
        line,
        uncached: Some(index),
    })
}

pub fn offset_position(line: &[Vec2], front: f64, offset: f64, viewer: Team) -> Vec2 {
    let amount = if viewer == Team::Dire {
        1.0 - front
    } else {
        front
    };
    // Live Dota 7.42a always orients `delta` along the caller's (`viewer`) lane direction
    // (negative pulls toward own base, positive pushes toward enemy base), even for enemy fronts.
    let delta = if viewer == Team::Dire {
        -offset
    } else {
        offset
    };
    let length = lane_length(line);
    lane_position(line, (amount * length + delta).clamp(0.0, length))
}

fn extreme(
    snapshot: &Snapshot,
    viewer: Team,
    team: Team,
    lane: u8,
    ignore_towers: bool,
    (line, other_lines): (&[Vec2], &[(u8, Vec<Vec2>)]),
    towers: &[(u8, u8, Vec2)],
) -> f64 {
    let allied = team == viewer;
    let mut value = if allied { 0.0f64 } else { 1.0 };
    for known in &snapshot.units {
        let unit = &known.unit;
        if !known.visible || unit.hp <= 0 || unit.team != team {
            continue;
        }
        let creep =
            bota_core::kind_def(unit.kind).lane_creep && snapshot.rules().wave_lanes.has_lane(lane);
        let tower = !ignore_towers
            && unit.kind == UnitKind::Tower
            && towers
                .iter()
                .any(|&(at, tier, pos)| at == lane && tier <= 3 && pos == unit.pos);
        if !creep && !tower {
            continue;
        }
        let (amount, distance) = along(line, unit.pos);
        if creep && !belongs_to_lane(lane, unit.pos, distance, other_lines) {
            continue;
        }
        let amount = if viewer == Team::Dire {
            1.0 - amount
        } else {
            amount
        };
        value = if allied {
            value.max(amount)
        } else {
            value.min(amount)
        };
    }
    value
}

fn belongs_to_lane(
    lane: u8,
    position: Vec2,
    distance: f64,
    other_lines: &[(u8, Vec<Vec2>)],
) -> bool {
    distance < 1000.0 * 1000.0
        && other_lines.iter().all(|(other, line)| {
            let (_, other_distance) = along(line, position);
            (distance.total_cmp(&other_distance).then(lane.cmp(other))).is_lt()
        })
}

fn work(
    line_segments: usize,
    total_segments: usize,
    units: usize,
    creeps: usize,
    towers_seen: usize,
    towers_map: usize,
) -> u64 {
    32 + 2 * units as u64
        + 4 * total_segments as u64
        + creeps as u64 * (4 + 2 * total_segments as u64)
        + towers_seen as u64 * (4 + 2 * line_segments as u64 + towers_map as u64)
}

fn along(line: &[Vec2], position: Vec2) -> (f64, f64) {
    along_point(line, point(position))
}

/// The progress along a lane of its nearest point to `position` (map coordinates, unchecked) and the squared
/// distance to it.
pub fn along_point(line: &[Vec2], position: [f64; 2]) -> (f64, f64) {
    let mut total = 0.0;
    let mut nearest = (f64::MAX, 0.0);
    for segment in line.windows(2) {
        let a = point(segment[0]);
        let b = point(segment[1]);
        let delta = [b[0] - a[0], b[1] - a[1]];
        let squared = delta[0] * delta[0] + delta[1] * delta[1];
        let length = squared.sqrt();
        let fraction = if squared == 0.0 {
            0.0
        } else {
            ((position[0] - a[0]) * delta[0] + (position[1] - a[1]) * delta[1]) / squared
        }
        .clamp(0.0, 1.0);
        let dx = position[0] - a[0] - delta[0] * fraction;
        let dy = position[1] - a[1] - delta[1] * fraction;
        let distance = dx * dx + dy * dy;
        if distance < nearest.0 {
            nearest = (distance, total + length * fraction);
        }
        total += length;
    }
    (if total > 0.0 { nearest.1 / total } else { 0.0 }, nearest.0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use bota_proto::MapId;
    #[test]
    fn a_creep_in_range_of_two_full_map_lanes_only_advances_the_closest() {
        let map = bota_core::map_of(MapId(0));
        let top = bota_core::rules::LANE_TOP;
        let mid = bota_core::rules::LANE_MID;
        let bot = bota_core::rules::LANE_BOT;
        let top_line = bota_core::lane_polyline(map, top);
        let mid_line = bota_core::lane_polyline(map, mid);
        let bot_line = bota_core::lane_polyline(map, bot);
        let position = top_line
            .windows(2)
            .flat_map(|pair| {
                [64, 128, 256, 512, 768, 1024].map(|distance| {
                    bota_core::point_along(pair[0], pair[1], bota_proto::Fixed::from_int(distance))
                })
            })
            .find(|&point| {
                let mid_distance = along(&mid_line, point).1;
                (1.0..1_000_000.0).contains(&mid_distance) && along(&bot_line, point).1 > 1.0
            })
            .expect("full-map lanes approach each other in base");
        assert!(belongs_to_lane(
            top,
            position,
            along(&top_line, position).1,
            &[(mid, mid_line.clone()), (bot, bot_line.clone())]
        ));
        assert!(!belongs_to_lane(
            mid,
            position,
            along(&mid_line, position).1,
            &[(top, top_line), (bot, bot_line)]
        ));
    }

}
