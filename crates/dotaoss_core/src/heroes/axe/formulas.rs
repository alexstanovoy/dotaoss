//! Pure formulas for Axe's abilities and innate.

use dotaoss_proto::{Angle, Fixed, Vec2};

use super::numbers::{CULLING_BLADE_ARMOR_PER_STACK_MILLI, ONE_MAN_ARMY_ARMOR_PCT};

/// The Strength One Man Army makes of total armor (`50%`); armor below zero takes Strength away
/// (Dota 7.42a, build 7029: -5.5 armor leaves 41.2 Strength at 38.45).
pub const fn one_man_army_strength(total_armor: Fixed) -> Fixed {
    Fixed {
        raw: (total_armor.raw as i64 * ONE_MAN_ARMY_ARMOR_PCT as i64 / 100) as i32,
    }
}

/// The armor, in tenths, one Culling Blade hero kill at 0-based `ult_level` adds for good.
pub const fn culling_blade_armor_bonus(ult_level: usize) -> i16 {
    let idx = if ult_level < CULLING_BLADE_ARMOR_PER_STACK_MILLI.len() {
        ult_level
    } else {
        CULLING_BLADE_ARMOR_PER_STACK_MILLI.len() - 1
    };
    (CULLING_BLADE_ARMOR_PER_STACK_MILLI[idx] / 100) as i16
}

/// Whether a unit at `at` that faces `facing` faces away from `from`: what Battle Hunger slows.
pub fn faces_away(at: Vec2, facing: Angle, from: Vec2) -> bool {
    const QUARTER_TURN_BRADS: u16 = 16_384;
    at != from && crate::facing_gap(facing, crate::facing_towards(at, from)) > QUARTER_TURN_BRADS
}
