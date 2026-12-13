//! Where things stand on a map, and the lines its lanes run along.
//!
//! Everything here follows from the map alone, so it is the same for every
//! match played on it.

use dotaoss_proto::{Angle, Fixed, Team, Vec2};

use crate::{HeroStart, MapDef, ShopGeometry, rules, segment_distance_squared};

/// The fountain position of a team. The jungle's is the map center.
#[inline]
pub fn fountain_pos(map: &MapDef, team: Team) -> Vec2 {
    match team {
        Team::Radiant => map.fountains[0],
        Team::Dire => map.fountains[1],
        Team::Neutral | Team::Demo => Vec2::from_ints(rules::MAP_SIZE / 2, rules::MAP_SIZE / 2),
    }
}

/// The minimum-distance rule for a scroll aimed at the fountain by naming no target.
/// Widened arithmetic also accepts the full signed wire coordinate range safely.
#[must_use]
pub fn may_scroll_to_fountain(from: Vec2, fountain: Vec2) -> bool {
    let horizontal = i128::from(from.x.raw) - i128::from(fountain.x.raw);
    let vertical = i128::from(from.y.raw) - i128::from(fountain.y.raw);
    let radius = i128::from(rules::SCROLL_FOUNTAIN_MIN_DISTANCE) << dotaoss_proto::Fixed::FRAC_BITS;
    horizontal * horizontal + vertical * vertical > radius * radius
}

/// Whether a unit of `team` standing at `pos` is in its home shop: within the
/// shop range of its own fountain, or anywhere when every shop is in range.
#[inline]
pub fn at_home_shop(map: &impl ShopGeometry, team: Team, pos: Vec2) -> bool {
    if map.easy_buy() {
        return true;
    }
    let fountain = match team {
        Team::Radiant => map.shop_fountains()[0],
        Team::Dire => map.shop_fountains()[1],
        Team::Neutral | Team::Demo => Vec2::from_ints(rules::MAP_SIZE / 2, rules::MAP_SIZE / 2),
    };
    pos.within(fountain, rules::units(map.shop_range()))
}

/// Either base shop serves every player, including access to their own stash.
#[inline]
pub fn at_base_shop(map: &impl ShopGeometry, pos: Vec2) -> bool {
    crate::reaches_stash(map, pos, Fixed::ZERO)
}

/// The map's player starts for one team, in entity order.
pub fn hero_starts(map: &MapDef, team: Team) -> &'static [HeroStart] {
    match team {
        Team::Radiant => map.hero_starts[0],
        Team::Dire => map.hero_starts[1],
        Team::Neutral | Team::Demo => &[],
    }
}

/// Where the team's first hero comes in.
pub fn hero_start_pos(map: &MapDef, team: Team) -> Vec2 {
    hero_start_for_slot(map, team, 0, &mut 0)
}

/// Select a numbered start by zero-based team slot. The cursor rotates through
/// the authored starts when a slot has no match.
pub fn hero_start_for_slot(map: &MapDef, team: Team, slot: usize, cursor: &mut u8) -> Vec2 {
    let starts = hero_starts(map, team);
    if starts.is_empty() {
        return fountain_landing_aim(map, team);
    }
    if let Some(slot) = slot.checked_add(1).and_then(|slot| u8::try_from(slot).ok())
        && let Some(start) = starts.iter().find(|start| start.team_slot == Some(slot))
    {
        return start.at;
    }
    let next = usize::from(*cursor) % starts.len();
    *cursor = ((next + 1) % starts.len()) as u8;
    starts[next].at
}

/// The fallback landing beside a fountain. Numbered player starts are separate.
pub fn fountain_landing_aim(map: &MapDef, team: Team) -> Vec2 {
    let offset = match team {
        Team::Radiant => Vec2::from_ints(rules::HERO_SPAWN_OFFSET, rules::HERO_SPAWN_OFFSET),
        Team::Dire => Vec2::from_ints(-rules::HERO_SPAWN_OFFSET, -rules::HERO_SPAWN_OFFSET),
        Team::Neutral | Team::Demo => Vec2::ZERO,
    };
    fountain_pos(map, team) + offset
}

/// Where a side's couriers stand up, as the game looks it up: by the player's
/// slot in the side, else the side's own spawn.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CourierSpots {
    /// The side's courier spawn, for a slot that has none of its own.
    pub team: Vec2,
    /// The side's authored courier spawn facing angle.
    pub team_facing: Angle,
    /// The spawns of the side's slots, the first slot's first.
    pub slots: &'static [Vec2],
    /// The authored facing angle of each slot's courier spawn, matching `slots`.
    pub slot_facings: &'static [Angle],
}

/// Where the courier of the side's `slot`-th player (from zero) stands up,
/// rises again and walks home to: the map's courier spawn for that slot, else
/// an available spawn for its side. Maps without courier spawns use the
/// fountain fallback.
pub fn courier_home_pos(map: &MapDef, team: Team, slot: usize) -> Vec2 {
    let spots = match (map.courier_spots, team) {
        (Some([radiant, _]), Team::Radiant) => radiant,
        (Some([_, dire]), Team::Dire) => dire,
        _ => return fountain_landing_aim(map, team),
    };
    spots
        .slots
        .get(slot)
        .or_else(|| spots.slots.first())
        .copied()
        .unwrap_or(spots.team)
}

/// The map-authored facing angle for the courier of the side's `slot`-th player.
pub fn courier_home_facing(map: &MapDef, team: Team, slot: usize) -> Angle {
    let spots = match (map.courier_spots, team) {
        (Some([radiant, _]), Team::Radiant) => radiant,
        (Some([_, dire]), Team::Dire) => dire,
        _ => return Angle::default(),
    };
    spots
        .slot_facings
        .get(slot)
        .or_else(|| spots.slot_facings.first())
        .copied()
        .unwrap_or(spots.team_facing)
}

/// The tier of the tower of a team standing exactly at a position, if one
/// does. A tower's health is not a way to tell, it varies by match.
pub fn tower_tier_at(map: &MapDef, team: Team, pos: Vec2) -> Option<u8> {
    let table = match team {
        Team::Radiant => map.radiant_towers,
        Team::Dire => map.dire_towers,
        Team::Neutral | Team::Demo => return None,
    };
    table
        .iter()
        .find(|&&(_, _, at)| at == pos)
        .map(|&(_, tier, _)| tier)
}

/// Whether the barracks of a team standing exactly at a position, if one
/// does, is the one that feeds the ranged creeps. A barracks' health is not a
/// way to tell either, a match may raise it.
pub fn barracks_ranged_at(map: &MapDef, team: Team, pos: Vec2) -> Option<bool> {
    let table = match team {
        Team::Radiant => map.barracks[0],
        Team::Dire => map.barracks[1],
        Team::Neutral | Team::Demo => return None,
    };
    table
        .iter()
        .find(|&&(_, _, at)| at == pos)
        .map(|&(_, ranged, _)| ranged)
}

/// The physical centerline of a lane, Radiant base first: from the Radiant
/// Ancient through the lane's corners to the Dire Ancient, and through the
/// lane's towers too on a map whose lanes run through them.
///
/// A side with no Ancient anchors its end at its own wave spawner instead.
/// An invalid lane has no centerline.
pub fn lane_polyline(map: &MapDef, lane: u8) -> Vec<Vec2> {
    let index = usize::from(lane);
    if index >= map.creep_spawns[0].len() {
        return Vec::new();
    }
    let tower_of = |table: &[(u8, u8, Vec2)], tier: u8| {
        table
            .iter()
            .find(|&&(tl, tt, _)| tl == lane && tt == tier)
            .map(|&(_, _, pos)| pos)
    };
    let anchor = |side: usize| map.ancients[side].unwrap_or(map.creep_spawns[side][index]);
    let mut line = vec![anchor(0)];
    if map.lane_through_towers {
        for tier in [3u8, 2, 1] {
            if let Some(pos) = tower_of(map.radiant_towers, tier) {
                line.push(pos);
            }
        }
    }
    if let Some(corners) = map.lane_corners.get(index) {
        line.extend_from_slice(corners);
    }
    if map.lane_through_towers {
        for tier in [1u8, 2, 3] {
            if let Some(pos) = tower_of(map.dire_towers, tier) {
                line.push(pos);
            }
        }
    }
    line.push(anchor(1));
    line
}

/// The waypoints a team's creeps push through on a lane, enemy base last.
///
/// Only what lies past the segment of the line nearest the wave's spawner
/// is kept, so a fresh wave never walks back towards its base first.
pub fn lane_route(map: &MapDef, team: Team, lane: u8) -> Vec<Vec2> {
    let mut line = lane_polyline(map, lane);
    if team == Team::Dire {
        line.reverse();
    }
    let spawn = creep_spawn_pos(map, team, lane);
    let mut nearest = (0usize, i64::MAX);
    for (at, seg) in line.windows(2).enumerate() {
        let d = segment_distance_squared(spawn, seg[0], seg[1]);
        if d < nearest.1 {
            nearest = (at, d);
        }
    }
    line.split_off((nearest.0 + 1).min(line.len()))
}

/// The creep spawn position of a team on a lane, or the map center without a lane.
#[inline]
pub fn creep_spawn_pos(map: &MapDef, team: Team, lane: u8) -> Vec2 {
    side_index(team)
        .and_then(|side| map.creep_spawns[side].get(usize::from(lane)))
        .copied()
        .unwrap_or(Vec2::from_ints(rules::MAP_SIZE / 2, rules::MAP_SIZE / 2))
}

/// Where a team sits in the per-team route tables. The jungle marches
/// nowhere and answers zero.
#[inline]
pub fn team_index(team: Team) -> usize {
    match team {
        Team::Radiant | Team::Neutral | Team::Demo => 0,
        Team::Dire => 1,
    }
}

/// The place of one of the two sides in a pair kept per side, Radiant's
/// first; nothing for the jungle, which keeps no such pair.
pub fn side_index(team: Team) -> Option<usize> {
    match team {
        Team::Radiant => Some(0),
        Team::Dire => Some(1),
        Team::Neutral | Team::Demo => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{DOTA_ID, map_of};

    #[test]
    fn a_tower_is_found_by_where_it_stands() {
        let map = map_of(DOTA_ID);
        for &(_, tier, pos) in map.radiant_towers {
            assert_eq!(tower_tier_at(map, Team::Radiant, pos), Some(tier));
            assert_eq!(tower_tier_at(map, Team::Dire, pos), None);
        }
        for &(_, tier, pos) in map.dire_towers {
            assert_eq!(tower_tier_at(map, Team::Dire, pos), Some(tier));
        }
        assert_eq!(
            tower_tier_at(map, Team::Radiant, Vec2::from_ints(1, 1)),
            None
        );
    }
}

#[cfg(test)]
mod order_legality_tests {
    use super::*;
    use dotaoss_proto::Fixed;

    #[test]
    fn order_legality_fountain_distance_handles_the_boundary_and_full_wire_range() {
        let edge = Vec2::from_ints(rules::SCROLL_FOUNTAIN_MIN_DISTANCE, 0);
        assert!(!may_scroll_to_fountain(edge, Vec2::ZERO));
        let outside = Vec2 {
            x: Fixed {
                raw: edge.x.raw + 1,
            },
            ..edge
        };
        assert!(may_scroll_to_fountain(outside, Vec2::ZERO));
        assert!(may_scroll_to_fountain(
            Vec2 {
                x: Fixed::MIN,
                y: Fixed::MIN
            },
            Vec2 {
                x: Fixed::MAX,
                y: Fixed::MAX
            }
        ));
    }
}
