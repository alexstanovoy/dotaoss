//! How one cell of a map's terrain table is read: the same bits on the wire
//! as in the server.

use dotaoss_proto::{Angle, Fixed, Vec2};

/// Bits of a terrain cell that hold its elevation tier.
const TIER_MASK: u8 = 0x1f;
/// The bit of a terrain cell that marks map-edge flight blockers (`dota.gnv` `0x04`).
const FLIGHT_BLOCKED_BIT: u8 = 0x20;
/// The bit of a terrain cell that marks river water.
const WATER_BIT: u8 = 0x40;
/// The bit of a terrain cell that marks ground a body may stand on.
const WALKABLE_BIT: u8 = 0x80;

/// Maximum Wandering Waters downstream movement speed and speed cap bonus (7.41+).
pub const WANDERING_WATERS_MAX_BONUS: i32 = 150;

/// One control node of a `dota_movespeed_modifier_path` spline (Wandering Waters or lane corridor).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct StreamNode {
    pub at: Vec2,
    pub radius: i32,
}

/// The elevation tier of a terrain cell.
#[inline]
pub const fn cell_tier(cell: u8) -> u8 {
    cell & TIER_MASK
}

/// Whether a terrain cell blocks flying units (map-edge flight blocker).
#[inline]
pub const fn cell_blocks_flight(cell: u8) -> bool {
    cell & FLIGHT_BLOCKED_BIT != 0
}

/// Whether a terrain cell is river water.
#[inline]
pub const fn cell_is_water(cell: u8) -> bool {
    cell & WATER_BIT != 0
}

/// Whether the terrain itself allows standing on a terrain cell.
#[inline]
pub const fn cell_is_walkable(cell: u8) -> bool {
    cell & WALKABLE_BIT != 0
}

/// Whether `pos` lies inside any segment tube of `corridors` (radius linearly interpolated).
pub fn point_in_stream_corridors(corridors: &[&[StreamNode]], pos: Vec2) -> bool {
    let (px64, py64) = (i64::from(pos.x.raw), i64::from(pos.y.raw));
    let (px, py) = (i128::from(pos.x.raw), i128::from(pos.y.raw));
    for corridor in corridors {
        for seg in corridor.windows(2) {
            let (a, b) = (seg[0], seg[1]);
            let r_max = i64::from(a.radius.max(b.radius).max(0)) << Fixed::FRAC_BITS;
            let (ax64, bx64) = (i64::from(a.at.x.raw), i64::from(b.at.x.raw));
            if px64 < ax64.min(bx64) - r_max || px64 > ax64.max(bx64) + r_max {
                continue;
            }
            let (ay64, by64) = (i64::from(a.at.y.raw), i64::from(b.at.y.raw));
            if py64 < ay64.min(by64) - r_max || py64 > ay64.max(by64) + r_max {
                continue;
            }
            let (ax, ay) = (i128::from(ax64), i128::from(ay64));
            let (dx, dy) = (i128::from(bx64) - ax, i128::from(by64) - ay);
            let len_sq = dx * dx + dy * dy;
            let (t_num, t_den) = if len_sq == 0 {
                (0, 1)
            } else {
                (((px - ax) * dx + (py - ay) * dy).clamp(0, len_sq), len_sq)
            };
            let cx = ax + dx * t_num / t_den;
            let cy = ay + dy * t_num / t_den;
            let r_raw = (i128::from(a.radius) << Fixed::FRAC_BITS)
                + (i128::from(b.radius - a.radius) << Fixed::FRAC_BITS) * t_num / t_den;
            let dist_sq = (px - cx) * (px - cx) + (py - cy) * (py - cy);
            if dist_sq <= r_raw * r_raw {
                return true;
            }
        }
    }
    false
}

/// Downstream tangent direction of the Wandering Waters stream containing `pos`, if any: Dota's
/// `CDOTA_Modifier_PathMoveSpeed` holds inside a path's tube (its radius interpolated along each
/// segment) and nowhere else, so a bank outside the tube gets no flow (7.42a: a hero at (8300,
/// 5000), 429 units from the nearest segment of radius 320, moves at its own speed).
///
/// Returned as a non-zero direction vector `(b.at - a.at)` of the nearest matching stream segment.
/// `in_river` says whether the map's river water lies under `pos`: the streams flow in the river
/// alone, so on dry ground or in a puddle a spell leaves (Slardar's) there is no flow.
pub fn stream_dir(streams: &[&[StreamNode]], pos: Vec2, in_river: bool) -> Option<Vec2> {
    if !in_river {
        return None;
    }
    let (px64, py64) = (i64::from(pos.x.raw), i64::from(pos.y.raw));
    let (px, py) = (i128::from(pos.x.raw), i128::from(pos.y.raw));
    let mut best: Option<(i128, Vec2)> = None;
    for stream in streams {
        for seg in stream.windows(2) {
            let (a, b) = (seg[0], seg[1]);
            let r_max = i64::from(a.radius.max(b.radius).max(0)) << Fixed::FRAC_BITS;
            let (ax64, bx64) = (i64::from(a.at.x.raw), i64::from(b.at.x.raw));
            if px64 < ax64.min(bx64) - r_max || px64 > ax64.max(bx64) + r_max {
                continue;
            }
            let (ay64, by64) = (i64::from(a.at.y.raw), i64::from(b.at.y.raw));
            if py64 < ay64.min(by64) - r_max || py64 > ay64.max(by64) + r_max {
                continue;
            }
            let (ax, ay) = (i128::from(ax64), i128::from(ay64));
            let (dx, dy) = (i128::from(bx64) - ax, i128::from(by64) - ay);
            let len_sq = dx * dx + dy * dy;
            if len_sq == 0 {
                continue;
            }
            let t_num = ((px - ax) * dx + (py - ay) * dy).clamp(0, len_sq);
            let cx = ax + dx * t_num / len_sq;
            let cy = ay + dy * t_num / len_sq;
            let r_raw = (i128::from(a.radius) << Fixed::FRAC_BITS)
                + (i128::from(b.radius - a.radius) << Fixed::FRAC_BITS) * t_num / len_sq;
            let dist_sq = (px - cx) * (px - cx) + (py - cy) * (py - cy);
            if dist_sq <= r_raw * r_raw && best.is_none_or(|(d, _)| dist_sq < d) {
                best = Some((dist_sq, b.at - a.at));
            }
        }
    }
    best.map(|(_, dir)| dir)
}

/// Wandering Waters move speed (and max speed cap) bonus (`0..=150`), matching Dota 7.42a
/// `CDOTA_Modifier_PathMoveSpeed`: `clamp((dot - 0.1) / 0.8, 0, 1) * 150`, with `dot` the cosine
/// between the unit's facing and the stream's flow. The fraction is kept: an east-facing unit on
/// a segment flowing (160, -416) gets 48.5586, not 49.
pub fn wandering_waters_bonus(facing: Angle, stream: Vec2) -> Fixed {
    let heading = crate::heading_of(facing);
    let (hx, hy) = (i128::from(heading.x.raw), i128::from(heading.y.raw));
    let h_len = (hx * hx + hy * hy).isqrt();
    let (sx, sy) = (i128::from(stream.x.raw), i128::from(stream.y.raw));
    let s_len = (sx * sx + sy * sy).isqrt();
    if h_len == 0 || s_len == 0 {
        return Fixed::ZERO;
    }
    // bonus = 150 * (dot - 0.1) / 0.8 = 150 * (10 * h.s - |h||s|) / (8 * |h||s|), in raw units.
    let lengths = h_len * s_len;
    let most = i128::from(WANDERING_WATERS_MAX_BONUS) << Fixed::FRAC_BITS;
    let raw = (most * (10 * (hx * sx + hy * sy) - lengths) / (8 * lengths)).clamp(0, most);
    Fixed { raw: raw as i32 }
}

/// [`wandering_waters_bonus`] rounded to whole units, for a reader that keeps whole speeds.
pub fn wandering_waters_bonus_speed(facing: Angle, stream: Vec2) -> i32 {
    (wandering_waters_bonus(facing, stream).raw + (1 << (Fixed::FRAC_BITS - 1))) >> Fixed::FRAC_BITS
}
