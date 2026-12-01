//! How one cell of a map's terrain table is read: the same bits on the wire
//! as in the server.

use bota_proto::{Angle, Fixed, Vec2};

/// Bits of a terrain cell that hold its elevation tier.
const TIER_MASK: u8 = 0x1f;
/// The bit of a terrain cell that marks map-edge flight blockers (`dota.gnv` `0x04`).
const FLIGHT_BLOCKED_BIT: u8 = 0x20;
/// The bit of a terrain cell that marks river water.
const WATER_BIT: u8 = 0x40;
/// The bit of a terrain cell that marks ground a body may stand on.
const WALKABLE_BIT: u8 = 0x80;

/// Extra bank margin (world units) for walkable water cells along a Wandering Waters stream.
const STREAM_WATER_BANK_MARGIN: i32 = 384;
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
    let (px, py) = (i128::from(pos.x.raw), i128::from(pos.y.raw));
    for corridor in corridors {
        for seg in corridor.windows(2) {
            let (a, b) = (seg[0], seg[1]);
            let (ax, ay) = (i128::from(a.at.x.raw), i128::from(a.at.y.raw));
            let (dx, dy) = (i128::from(b.at.x.raw) - ax, i128::from(b.at.y.raw) - ay);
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

/// Downstream tangent direction of the Wandering Waters stream containing `pos`, if any.
///
/// Returned as a non-zero direction vector `(b.at - a.at)` of the nearest matching stream segment.
/// When `is_water` is true, allows a small flooded-bank margin so every water cell in the stream
/// channel receives the stream's flow without reaching the central mid river.
pub fn stream_dir(streams: &[&[StreamNode]], pos: Vec2, is_water: bool) -> Option<Vec2> {
    let (px, py) = (i128::from(pos.x.raw), i128::from(pos.y.raw));
    let bank = if is_water {
        i128::from(STREAM_WATER_BANK_MARGIN) << Fixed::FRAC_BITS
    } else {
        0
    };
    let mut best: Option<(i128, Vec2)> = None;
    for stream in streams {
        for seg in stream.windows(2) {
            let (a, b) = (seg[0], seg[1]);
            let (ax, ay) = (i128::from(a.at.x.raw), i128::from(a.at.y.raw));
            let (dx, dy) = (i128::from(b.at.x.raw) - ax, i128::from(b.at.y.raw) - ay);
            let len_sq = dx * dx + dy * dy;
            if len_sq == 0 {
                continue;
            }
            let t_num = ((px - ax) * dx + (py - ay) * dy).clamp(0, len_sq);
            let cx = ax + dx * t_num / len_sq;
            let cy = ay + dy * t_num / len_sq;
            let r_raw = (i128::from(a.radius) << Fixed::FRAC_BITS)
                + (i128::from(b.radius - a.radius) << Fixed::FRAC_BITS) * t_num / len_sq
                + bank;
            let dist_sq = (px - cx) * (px - cx) + (py - cy) * (py - cy);
            if dist_sq <= r_raw * r_raw && best.is_none_or(|(d, _)| dist_sq < d) {
                best = Some((dist_sq, b.at - a.at));
            }
        }
    }
    best.map(|(_, dir)| dir)
}

/// Wandering Waters move speed (and max speed cap) bonus in whole units (`0..=150`), matching
/// Dota 7.42a `CDOTA_Modifier_PathMoveSpeed`: `clamp((dot - 0.1) / 0.8, 0, 1) * 150`.
pub fn wandering_waters_bonus_speed(facing: Angle, stream: Vec2) -> i32 {
    let heading = crate::heading_of(facing);
    let (hx, hy) = (i128::from(heading.x.raw), i128::from(heading.y.raw));
    let h_len = (hx * hx + hy * hy).isqrt();
    let (sx, sy) = (i128::from(stream.x.raw), i128::from(stream.y.raw));
    let s_len = (sx * sx + sy * sy).isqrt();
    if h_len == 0 || s_len == 0 {
        return 0;
    }
    let dot_milli = (hx * sx + hy * sy) * 1000 / (h_len * s_len);
    let num = (dot_milli - 100).clamp(0, 800);
    ((num * i128::from(WANDERING_WATERS_MAX_BONUS) + 400) / 800) as i32
}
