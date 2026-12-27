//! The ordinary, no-creep pregame movement slice. See native_laning.md for behaviour and coverage.

use super::COMMAND_RETRY_TICKS;
use super::{Budget, Seat};
use dotaoss_bot_sdk::memory::Snapshot;
use dotaoss_client_sdk::IssuedOrder;
use dotaoss_proto::{EntityId, Fixed, Order, Team, UnitKind, UnitView, Vec2};
use std::sync::OnceLock;

const FRONT_OFFSET: Fixed = Fixed::from_int(300);
const MOVE_TOLERANCE: Fixed = Fixed::from_int(100);
const MAX_LANE_POINTS: usize = 32;
static GEOMETRY: OnceLock<[Option<Geometry>; 2]> = OnceLock::new();

#[derive(Clone, Copy)]
struct Geometry {
    front: Vec2,
    target: Vec2,
}

/// A controller-owned action, not an observation of the unit's executing order.
#[derive(Clone, Copy)]
pub struct Movement {
    pub source: EntityId,
    destination: Option<Vec2>,
    issued_at: u32,
}

impl Movement {
    pub fn order(self) -> Order {
        Order::Move {
            target: self.destination.map_or(
                dotaoss_proto::NavTarget::None,
                dotaoss_proto::NavTarget::Pos,
            ),
        }
    }
}

pub(super) fn movement(
    previous: Option<Movement>,
    source: EntityId,
    position: Vec2,
    target: Vec2,
    tick: u32,
) -> Option<Movement> {
    if position.within(target, MOVE_TOLERANCE) {
        // Clear this controller's movement without cancelling unrelated actions.
        return previous
            .filter(|action| action.destination.is_some())
            .map(|_| Movement {
                source,
                destination: None,
                issued_at: tick,
            });
    }
    if previous.is_some_and(|action| {
        action.destination == Some(target)
            && tick.saturating_sub(action.issued_at) < COMMAND_RETRY_TICKS
    }) {
        return None;
    }
    Some(Movement {
        source,
        destination: Some(target),
        issued_at: tick,
    })
}

pub(super) fn publish<B: Budget>(
    meter: &mut B,
    state: &mut Seat<'_>,
    action: Option<Movement>,
) -> Result<Option<f64>, B::Error> {
    if let Some(action) = action {
        state.order(meter, IssuedOrder::hero(action.order()))?;
        state.bot.native_laning = Some(action);
    }
    Ok(None)
}

pub fn prepare() {
    GEOMETRY.get_or_init(|| {
        let map = dotaoss_core::map_of(dotaoss_core::DOTA_ID);
        let mut line = dotaoss_core::lane_polyline(map, dotaoss_core::rules::LANE_MID);
        let build = |towers: &[(u8, u8, Vec2)], line: &[Vec2]| {
            let front = towers
                .iter()
                .find(|&&(lane, tier, _)| lane == dotaoss_core::rules::LANE_MID && tier == 1)?
                .2;
            Some(Geometry {
                front,
                target: goal_on_line(line, front)?,
            })
        };
        let radiant = build(map.radiant_towers, &line);
        line.reverse();
        [radiant, build(map.dire_towers, &line)]
    });
}

pub(super) fn pregame_target<B: Budget>(
    meter: &mut B,
    snapshot: &Snapshot,
    own: &UnitView,
) -> Result<Option<Vec2>, B::Error> {
    let side = usize::from(own.team == Team::Dire);
    let Some(geometry) = GEOMETRY.get().and_then(|goals| goals[side]) else {
        return Ok(None);
    };
    for known in &snapshot.units {
        meter.charge(1)?;
        if known.visible
            && known.unit.team == own.team
            && known.unit.hp > 0
            && dotaoss_core::kind_def(known.unit.kind).creep
        {
            return Ok(None);
        }
    }
    for known in &snapshot.units {
        meter.charge(1)?;
        if known.visible
            && known.unit.kind == UnitKind::Tower
            && known.unit.team == own.team
            && known.unit.hp > 0
            && known.unit.pos == geometry.front
        {
            return Ok(Some(geometry.target));
        }
    }
    Ok(None)
}

pub fn goal_on_line(line: &[Vec2], front: Vec2) -> Option<Vec2> {
    if line.is_empty() || line.len() > MAX_LANE_POINTS {
        return None;
    }
    let (index, mut position) = if let Some(index) = line.iter().position(|&point| point == front) {
        (index, front)
    } else if line.len() >= 2 {
        project_onto_line(line, front)?
    } else {
        return None;
    };
    let mut remaining = FRONT_OFFSET;
    for &point in line[..index].iter().rev() {
        let length = Fixed {
            raw: dotaoss_core::isqrt64(position.distance_squared(point)) as i32,
        };
        if remaining <= length {
            return Some(dotaoss_core::point_along(position, point, remaining));
        }
        remaining -= length;
        position = point;
    }
    Some(position)
}

fn project_onto_line(line: &[Vec2], target: Vec2) -> Option<(usize, Vec2)> {
    let (tx, ty) = (i128::from(target.x.raw), i128::from(target.y.raw));
    let mut best: Option<(i128, usize, Vec2)> = None;
    for (seg, pair) in line.windows(2).enumerate() {
        let (a, b) = (pair[0], pair[1]);
        let (ax, ay) = (i128::from(a.x.raw), i128::from(a.y.raw));
        let (dx, dy) = (i128::from(b.x.raw) - ax, i128::from(b.y.raw) - ay);
        let len_sq = dx * dx + dy * dy;
        let (px, py) = if len_sq == 0 {
            (ax, ay)
        } else {
            let t = ((tx - ax) * dx + (ty - ay) * dy).clamp(0, len_sq);
            (ax + dx * t / len_sq, ay + dy * t / len_sq)
        };
        let dist_sq = (tx - px) * (tx - px) + (ty - py) * (ty - py);
        if best.is_none_or(|(d, _, _)| dist_sq < d) {
            best = Some((
                dist_sq,
                seg + 1,
                Vec2 {
                    x: Fixed { raw: px as i32 },
                    y: Fixed { raw: py as i32 },
                },
            ));
        }
    }
    best.map(|(_, index, pos)| (index, pos))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_changed_movement_target_replaces_an_unexpired_lease() {
        let source = EntityId::new(1, 0);
        let first = Vec2::from_ints(1000, 1000);
        let changed = Vec2::from_ints(1200, 1000);
        let previous = movement(None, source, Vec2::ZERO, first, 10).expect("first command");
        let replacement = movement(Some(previous), source, Vec2::ZERO, changed, 11)
            .expect("retarget without waiting");
        assert_eq!(
            replacement.order(),
            Order::Move {
                target: dotaoss_proto::NavTarget::Pos(changed)
            }
        );
    }
}
