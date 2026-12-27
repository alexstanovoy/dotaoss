//! Lane geometry and lane fronts derived from the client's own observations, never hidden units.
#![expect(
    clippy::float_arithmetic,
    reason = "the API returns normalized geometry of the configured lane"
)]

use crate::geometry::point;
use crate::memory::Snapshot;
use dotaoss_core::{MapDef, lane_polyline, rules};
use dotaoss_proto::{Fixed, MatchRules, Team, UnitKind, UnitView, Vec2, WorldView};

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

fn orient(raw_amount: f64, perspective: Team) -> f64 {
    if perspective == Team::Dire {
        1.0 - raw_amount
    } else {
        raw_amount
    }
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

pub fn distance(a: Vec2, b: Vec2) -> f64 {
    dotaoss_core::isqrt64(a.distance_squared(b)) as f64 / 65536.0
}

pub fn lane_length(line: &[Vec2]) -> f64 {
    line.windows(2)
        .map(|points| distance(points[0], points[1]))
        .sum()
}

pub fn lane_position(line: &[Vec2], remaining: f64) -> Vec2 {
    position_along_polyline(line, remaining, distance)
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
    if lane >= snapshot.map.lanes.min(3) {
        return Ok(Front {
            amount: 0.0,
            line: Vec::new(),
            uncached: None,
        });
    }
    let index =
        6 * usize::from(team == Team::Dire) + 2 * usize::from(lane) + usize::from(ignore_towers);
    if let Some(value) = snapshot.lane_fronts.get().get(index).copied().flatten() {
        charge(if position { 128 } else { cached_cost })?;
        let line = if position {
            dotaoss_core::lane_polyline(snapshot.map, lane)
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
    let other_lanes = [rules::LANE_MID, rules::LANE_TOP, rules::LANE_BOT]
        .into_iter()
        .filter(|&other| wave_lanes.has_lane(lane) && wave_lanes.has_lane(other) && other != lane);
    charge(128 * (1 + other_lanes.clone().count() as u64))?;
    let line = dotaoss_core::lane_polyline(snapshot.map, lane);
    let mut other_lines: Vec<_> = other_lanes
        .map(|other| (other, dotaoss_core::lane_polyline(snapshot.map, other)))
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
        if has_wave_lane && dotaoss_core::kind_def(unit.kind).lane_creep {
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
    other_lines.push((lane, line));
    let value = observed_fronts(
        snapshot
            .units
            .iter()
            .filter(|known| known.visible && known.unit.team == team)
            .map(|known| &known.unit),
        snapshot.map,
        snapshot.rules(),
        viewer,
        ignore_towers,
        &other_lines,
    )
    .get(viewer, team, lane);
    let line = other_lines
        .pop()
        .map_or_else(|| lane_polyline(snapshot.map, lane), |(_, line)| line);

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

/// Observed wave/tower front progress across all three lanes (`[MID, TOP, BOT]`) from the
/// viewing team's perspective (`0.0` at own base, `1.0` at enemy base).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LaneFronts {
    /// Furthest forward observed allied creep (or living tier 1-3 tower) along each lane.
    pub own: [f64; 3],
    /// Furthest forward observed enemy creep (or living tier 1-3 tower) along each lane, measured
    /// from the viewing team's base (`1.0` when nothing hostile is observed in that lane).
    pub enemy: [f64; 3],
}

impl LaneFronts {
    /// The observed front for `team` on `lane` (`0 = MID`, `1 = TOP`, `2 = BOT`), from `viewer`'s
    /// perspective.
    #[must_use]
    pub fn get(&self, viewer: Team, team: Team, lane: u8) -> f64 {
        let idx = usize::from(lane);
        if idx >= 3 {
            return 0.0;
        }
        if team == viewer {
            self.own[idx]
        } else {
            self.enemy[idx]
        }
    }
}

/// Computes all six observed lane fronts (`[own, enemy] x [MID, TOP, BOT]`) in a single pass over
/// `view.units`.
#[must_use]
pub fn lane_fronts(
    view: &WorldView,
    map: &MapDef,
    match_rules: MatchRules,
    viewer: Team,
    ignore_towers: bool,
) -> LaneFronts {
    let lines: Vec<_> = (0..map.lanes.min(3))
        .map(|lane| (lane, lane_polyline(map, lane)))
        .collect();
    observed_fronts(
        view.units.iter(),
        map,
        match_rules,
        viewer,
        ignore_towers,
        &lines,
    )
}

fn observed_fronts<'a>(
    units: impl Iterator<Item = &'a UnitView>,
    map: &MapDef,
    match_rules: MatchRules,
    viewer: Team,
    ignore_towers: bool,
    lines: &[(u8, Vec<Vec2>)],
) -> LaneFronts {
    let mut own = [0.0f64; 3];
    let mut foe = [0.0f64; 3];
    foe[..usize::from(map.lanes).min(3)].fill(1.0);
    for unit in units.filter(|u| u.hp > 0 && (u.team == viewer || u.team == viewer.enemy())) {
        let projection = if dotaoss_core::kind_def(unit.kind).lane_creep {
            lines
                .iter()
                .filter(|(lane, line)| match_rules.wave_lanes.has_lane(*lane) && line.len() >= 2)
                .map(|(lane, line)| (*lane, along_polyline(line, unit.pos)))
                .min_by(|(left, (_, d)), (right, (_, e))| d.total_cmp(e).then(left.cmp(right)))
                .filter(|(_, (_, distance))| *distance < 1000.0 * 1000.0)
                .map(|(lane, (amount, _))| (lane, amount))
        } else if !ignore_towers && unit.kind == UnitKind::Tower {
            let towers = if unit.team == Team::Radiant {
                map.radiant_towers
            } else {
                map.dire_towers
            };
            towers.iter().find_map(|&(lane, tier, pos)| {
                if tier > 3 || unit.pos != pos {
                    return None;
                }
                let (_, line) = lines.iter().find(|(at, _)| *at == lane)?;
                Some((lane, along_polyline(line, pos).0))
            })
        } else {
            None
        };
        let Some((lane, raw)) = projection else {
            continue;
        };
        let progress = if viewer == Team::Dire { 1.0 - raw } else { raw }.clamp(0.0, 1.0);
        let i = usize::from(lane);
        if unit.team == viewer {
            own[i] = own[i].max(progress);
        } else {
            foe[i] = foe[i].min(progress);
        }
    }
    LaneFronts { own, enemy: foe }
}

#[cfg(test)]
mod tests {
    use super::*;
    use dotaoss_client_sdk::test_fixtures::unit_row;
    use dotaoss_core::{DOTA_ID, map_of, rules_for};
    use dotaoss_proto::{MapId, RulePreset};

    fn stub_unit(id: u32, kind: UnitKind, team: Team, pos: Vec2, hp: i32) -> UnitView {
        let mut unit = unit_row(id, kind, hp);
        unit.team = team;
        unit.pos = pos;
        unit.owner = None;
        unit
    }

    fn lane_point(map: &MapDef, lane: u8, amount: f64) -> Vec2 {
        let line = lane_polyline(map, lane);
        lane_position(&line, lane_length(&line) * amount)
    }

    fn empty_view(viewer: Team) -> WorldView {
        WorldView {
            tick: dotaoss_proto::Tick::new(1),
            viewer: Some(viewer),
            ..WorldView::default()
        }
    }

    #[test]
    fn nearest_lane_identifies_each_lane_and_is_symmetric_across_teams() {
        let map = map_of(DOTA_ID);
        for expected in LANES {
            let pos = lane_point(map, expected, 0.35);
            let (found_rad, rad) =
                nearest_lane(map, pos, Team::Radiant).expect("radiant nearest lane");
            let (found_dire, dire) = nearest_lane(map, pos, Team::Dire).expect("dire nearest lane");
            assert_eq!(found_rad, expected);
            assert_eq!(found_dire, expected);
            assert!((rad.amount - 0.35).abs() < 1e-3, "rad={rad:?}");
            assert!((rad.amount + dire.amount - 1.0).abs() < 1e-6);
            assert!(rad.distance < 1.0);
            assert!((rad.distance - dire.distance).abs() < 1e-6);
        }
    }

    #[test]
    fn lane_fronts_track_visible_creeps_and_tower_fallback() {
        let map = map_of(DOTA_ID);
        let match_rules = rules_for(DOTA_ID, RulePreset::Default);
        let mut view = empty_view(Team::Radiant);

        let mid_t2 = map
            .radiant_towers
            .iter()
            .find(|&&(lane, tier, _)| lane == rules::LANE_MID && tier == 2)
            .expect("radiant mid t2")
            .2;
        view.units
            .push(stub_unit(1, UnitKind::Tower, Team::Radiant, mid_t2, 2000));

        let creep_pos = lane_point(map, rules::LANE_TOP, 0.62);
        view.units.push(stub_unit(
            2,
            UnitKind::CreepMelee,
            Team::Radiant,
            creep_pos,
            550,
        ));
        let enemy_pos = lane_point(map, rules::LANE_BOT, 0.44);
        view.units.push(stub_unit(
            3,
            UnitKind::CreepRanged,
            Team::Dire,
            enemy_pos,
            300,
        ));

        let with_towers = lane_fronts(&view, map, match_rules, Team::Radiant, false);
        let without_towers = lane_fronts(&view, map, match_rules, Team::Radiant, true);

        let mid_line = lane_polyline(map, rules::LANE_MID);
        let t2_expected = along_polyline(&mid_line, mid_t2).0;
        assert!((with_towers.own[usize::from(rules::LANE_MID)] - t2_expected).abs() < 1e-6);
        assert_eq!(without_towers.own[usize::from(rules::LANE_MID)], 0.0);
        assert!((with_towers.own[usize::from(rules::LANE_TOP)] - 0.62).abs() < 1e-3);
        assert!((with_towers.enemy[usize::from(rules::LANE_BOT)] - 0.44).abs() < 1e-3);
        assert_eq!(with_towers.enemy[usize::from(rules::LANE_TOP)], 1.0);
    }

    #[test]
    fn dead_or_off_lane_creeps_do_not_move_fronts() {
        let map = map_of(DOTA_ID);
        let match_rules = rules_for(DOTA_ID, RulePreset::Default);
        let mut view = empty_view(Team::Radiant);
        let top_mid = lane_point(map, rules::LANE_TOP, 0.5);
        view.units.push(stub_unit(
            1,
            UnitKind::CreepMelee,
            Team::Radiant,
            top_mid,
            0,
        ));
        let fronts = lane_fronts(&view, map, match_rules, Team::Radiant, true);
        assert_eq!(fronts.own, [0.0, 0.0, 0.0]);
        assert_eq!(fronts.enemy, [1.0, 1.0, 1.0]);
    }
    #[test]
    fn a_creep_in_range_of_two_full_map_lanes_only_advances_the_closest() {
        let map = dotaoss_core::map_of(MapId(0));
        let top = rules::LANE_TOP;
        let mid = rules::LANE_MID;
        let bot = rules::LANE_BOT;
        let top_line = dotaoss_core::lane_polyline(map, top);
        let mid_line = dotaoss_core::lane_polyline(map, mid);
        let bot_line = dotaoss_core::lane_polyline(map, bot);
        let position = top_line
            .windows(2)
            .flat_map(|pair| {
                [64, 128, 256, 512, 768, 1024].map(|distance| {
                    dotaoss_core::point_along(
                        pair[0],
                        pair[1],
                        dotaoss_proto::Fixed::from_int(distance),
                    )
                })
            })
            .find(|&point| {
                let mid_distance = along_polyline(&mid_line, point).1;
                (1.0..1_000_000.0).contains(&mid_distance)
                    && along_polyline(&bot_line, point).1 > 1.0
            })
            .expect("full-map lanes approach each other in base");
        let mut view = empty_view(Team::Radiant);
        view.units.push(stub_unit(
            1,
            UnitKind::CreepMelee,
            Team::Radiant,
            position,
            550,
        ));
        let fronts = lane_fronts(
            &view,
            map,
            rules_for(map.id, RulePreset::Default),
            Team::Radiant,
            true,
        );
        assert!(fronts.get(Team::Radiant, Team::Radiant, top) > 0.0);
        assert_eq!(fronts.get(Team::Radiant, Team::Radiant, mid), 0.0);
    }
}
