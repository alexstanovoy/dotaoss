//! Pure formulas for Gyrocopter's abilities and innate.

use dotaoss_proto::{Fixed, Vec2};

use super::numbers::AFTERBURNER_BASE_DURATION_MS;
use crate::Ms;

/// Afterburner stack duration in ticks at `hero_level` (`4.9 + 0.1 * hero_level` seconds).
pub const fn afterburner_duration_ticks(hero_level: u8) -> u16 {
    let ms = AFTERBURNER_BASE_DURATION_MS + (hero_level as u32) * 100;
    Ms(ms).ticks() as u16
}

/// Center position of Call Down strike `index` (`0`, `1`, `2`) starting at `target` and
/// advancing along the unit direction from `origin` to `target` by `separation` units per strike.
pub fn call_down_strike_pos(origin: Vec2, target: Vec2, index: u8, separation: i32) -> Vec2 {
    if index == 0 {
        return target;
    }
    let dx = i64::from(target.x.raw) - i64::from(origin.x.raw);
    let dy = i64::from(target.y.raw) - i64::from(origin.y.raw);
    let dist_sq = dx.saturating_mul(dx).saturating_add(dy.saturating_mul(dy));
    let dist = (dist_sq.max(0) as u64).isqrt() as i64;
    let step = i64::from(separation) * i64::from(index) * i64::from(Fixed::ONE.raw);
    if dist == 0 {
        return Vec2 {
            x: Fixed {
                raw: target.x.raw.saturating_add(step as i32),
            },
            y: target.y,
        };
    }
    Vec2 {
        x: Fixed {
            raw: target.x.raw.saturating_add((dx * step / dist) as i32),
        },
        y: Fixed {
            raw: target.y.raw.saturating_add((dy * step / dist) as i32),
        },
    }
}
