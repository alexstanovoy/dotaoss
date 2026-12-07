//! Lane geometry and observed lane fronts derived purely from a client's view.
//!
//! Every query reads only the map's static lane polylines, the match rules, and units present in
//! the caller's [`WorldView`]; hidden or fogged units are never inferred.
#![expect(
    clippy::float_arithmetic,
    reason = "lane progress, polyline distances, and interpolation operate in world-unit floats"
)]

use bota_core::{MapDef, lane_polyline, rules};
use bota_proto::{Fixed, MatchRules, Team, UnitKind, Vec2, WorldView};

/// The three standard lanes ordered to match [`rules::LANE_MID`], [`rules::LANE_TOP`], and
/// [`rules::LANE_BOT`].
pub const LANES: [u8; 3] = [rules::LANE_MID, rules::LANE_TOP, rules::LANE_BOT];

/// Maximum perpendicular distance from a lane polyline at which a lane creep counts toward that
/// lane's front.
const LANE_BELONG_DISTANCE_SQ: f64 = 1_000.0 * 1_000.0;

/// Projection of a map position onto one lane polyline.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LaneProgress {
    /// Normalized progress along the lane in `[0.0, 1.0]` from `perspective`'s base toward the
    /// opposing base.
    pub amount: f64,
    /// Perpendicular Euclidean distance in world units from the position to the lane polyline.
    pub distance: f64,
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
    ))
}

/// Observed front progress of `team` on `lane` from `viewer`'s perspective (`0.0` at `viewer`'s
/// base, `1.0` at the enemy base).
///
/// Only living units present in `view.units` are considered: lane creeps whose closest active wave
/// lane is `lane` (within 1,000 world units), plus living tier 1-3 lane towers unless
/// `ignore_towers` is set.
#[must_use]
pub fn lane_front_amount(
    view: &WorldView,
    map: &MapDef,
    match_rules: MatchRules,
    viewer: Team,
    team: Team,
    lane: u8,
    ignore_towers: bool,
) -> f64 {
    if lane >= map.lanes || usize::from(lane) >= 3 {
        return 0.0;
    }
    lane_fronts(view, map, match_rules, viewer, ignore_towers).get(viewer, team, lane)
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
    let enemy = viewer.enemy();
    let lane_count = usize::from(map.lanes).min(3);
    let mut polylines: [Vec<Vec2>; 3] = [Vec::new(), Vec::new(), Vec::new()];
    for (lane, polyline) in polylines.iter_mut().enumerate().take(lane_count) {
        *polyline = lane_polyline(map, lane as u8);
    }

    let mut own = [0.0f64; 3];
    let mut foe = [1.0f64; 3];
    // Non-existent lanes on single-lane maps stay at 0.0 for both sides.
    for slot in &mut foe[lane_count..3] {
        *slot = 0.0;
    }

    for unit in &view.units {
        if unit.hp <= 0 || (unit.team != viewer && unit.team != enemy) {
            continue;
        }
        let is_own = unit.team == viewer;
        let is_creep = bota_core::kind_def(unit.kind).lane_creep;
        let is_tower = !ignore_towers && unit.kind == UnitKind::Tower;
        if !is_creep && !is_tower {
            continue;
        }

        if is_creep {
            let mut best: Option<(usize, f64, f64)> = None;
            for (lane, line) in polylines.iter().enumerate().take(lane_count) {
                if !match_rules.wave_lanes.has_lane(lane as u8) || line.len() < 2 {
                    continue;
                }
                let (raw_amount, dist_sq) = along_polyline(line, unit.pos);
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
            if let Some((lane, raw_amount, dist_sq)) = best
                && dist_sq < LANE_BELONG_DISTANCE_SQ
            {
                let progress = orient(raw_amount, viewer).clamp(0.0, 1.0);
                if is_own {
                    own[lane] = own[lane].max(progress);
                } else {
                    foe[lane] = foe[lane].min(progress);
                }
            }
        } else if is_tower {
            let towers = if unit.team == Team::Radiant {
                map.radiant_towers
            } else {
                map.dire_towers
            };
            if let Some(&(lane, _, _)) = towers.iter().find(|&&(at, tier, pos)| {
                tier <= 3 && pos == unit.pos && usize::from(at) < lane_count
            }) {
                let idx = usize::from(lane);
                let (raw_amount, _) = along_polyline(&polylines[idx], unit.pos);
                let progress = orient(raw_amount, viewer).clamp(0.0, 1.0);
                if is_own {
                    own[idx] = own[idx].max(progress);
                } else {
                    foe[idx] = foe[idx].min(progress);
                }
            }
        }
    }

    LaneFronts { own, enemy: foe }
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

fn position_along_polyline(line: &[Vec2], mut remaining: f64) -> Vec2 {
    for pair in line.windows(2) {
        let len = segment_distance(pair[0], pair[1]);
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
fn along_polyline(line: &[Vec2], pos: Vec2) -> (f64, f64) {
    let p = point(pos);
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

#[cfg(test)]
mod tests {
    use super::*;
    use bota_core::{DOTA_ID, map_of, rules_for};
    use bota_proto::{Angle, Attributes, EntityId, RulePreset, StatusFlags, UnitView};

    fn stub_unit(id: u32, kind: UnitKind, team: Team, pos: Vec2, hp: i32) -> UnitView {
        UnitView {
            id: EntityId {
                idx: id,
                generation: 1,
            },
            kind,
            team,
            pos,
            facing: Angle { brads: 0 },
            hp,
            max_hp: hp.max(1),
            mana: 0,
            max_mana: 0,
            move_speed: Fixed::from_int(300),
            attack_damage: 20,
            attack_damage_min: 19,
            attack_damage_max: 21,
            attack_range: Fixed::from_int(150),
            attack_speed: 100,
            attack_speed_fraction: 0,
            attack_time: 1000,
            attack_point: 300,
            armor: Fixed::ZERO,
            magic_resist: Fixed::ZERO,
            vision_radius: Some(Fixed::from_int(800)),
            true_sight_radius: None,
            bound: Fixed::from_int(24),
            collision: Fixed::from_int(16),
            statuses: StatusFlags { bits: 0 },
            active_item: None,
            activity: bota_proto::ActivityView::default(),
            barriers: Vec::new(),
            attributes: Attributes {
                strength: Fixed::ZERO,
                agility: Fixed::ZERO,
                intelligence: Fixed::ZERO,
            },
            primary: None,
            hero: None,
            owner: None,
            level: 1,
            abilities: Vec::new(),
            items: Vec::new(),
            effects: Vec::new(),
            hp_regen: Fixed::ZERO,
            mana_regen: Fixed::ZERO,
            town_portal: None,
            neutral_creep: None,
            cast: None,
            queue: Vec::new(),
            status_resist: Fixed::ZERO,
            evasion: Fixed::ZERO,
            seen_by: None,
            hit_health: None,
            vision_grant: None,
            cast_rates: None,
            gathering: None,
            lit_for: None,
            forced: None,
            channel: None,
            creep_tier: None,
            action_phase: None,
            controllable_by: None,
            is_illusion: false,
            model_team_override: None,
            neutral: None,
            control_host: None,
            template: None,
            summoned_by: None,
            deny: None,
            objective_ready: None,
            ability_layout_epoch: 0,
        }
    }

    fn empty_view(viewer: Team) -> WorldView {
        WorldView {
            tick: 1,
            viewer: Some(viewer),
            ..WorldView::default()
        }
    }

    #[test]
    fn radiant_and_dire_lane_progress_are_symmetric_and_roundtrip_location() {
        let map = map_of(DOTA_ID);
        for lane in LANES {
            let pos = lane_location(map, lane, 0.35, Team::Radiant).expect("valid lane");
            let rad = lane_progress(map, lane, pos, Team::Radiant).expect("radiant progress");
            let dire = lane_progress(map, lane, pos, Team::Dire).expect("dire progress");
            assert!((rad.amount - 0.35).abs() < 1e-3, "rad={rad:?}");
            assert!((rad.amount + dire.amount - 1.0).abs() < 1e-6);
            assert!(rad.distance < 1.0);
            assert!((rad.distance - dire.distance).abs() < 1e-6);
        }
        assert!(lane_progress(map, 9, Vec2::ZERO, Team::Radiant).is_none());
        assert!(lane_location(map, 9, 0.5, Team::Radiant).is_none());
    }

    #[test]
    fn nearest_lane_identifies_each_lane_midpoint() {
        let map = map_of(DOTA_ID);
        for expected in LANES {
            let mid = lane_location(map, expected, 0.5, Team::Radiant).expect("midpoint");
            let (found, progress) =
                nearest_lane(map, mid, Team::Radiant).expect("nearest lane exists");
            assert_eq!(found, expected);
            assert!((progress.amount - 0.5).abs() < 1e-3);
            assert!(progress.distance < 1.0);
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

        let creep_pos = lane_location(map, rules::LANE_TOP, 0.62, Team::Radiant).expect("top");
        view.units.push(stub_unit(
            2,
            UnitKind::CreepMelee,
            Team::Radiant,
            creep_pos,
            550,
        ));
        let enemy_pos = lane_location(map, rules::LANE_BOT, 0.44, Team::Radiant).expect("bot");
        view.units.push(stub_unit(
            3,
            UnitKind::CreepRanged,
            Team::Dire,
            enemy_pos,
            300,
        ));

        let with_towers = lane_fronts(&view, map, match_rules, Team::Radiant, false);
        let without_towers = lane_fronts(&view, map, match_rules, Team::Radiant, true);

        let t2_expected = lane_progress(map, rules::LANE_MID, mid_t2, Team::Radiant)
            .expect("t2")
            .amount;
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
        let top_mid = lane_location(map, rules::LANE_TOP, 0.5, Team::Radiant).expect("top");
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
}
