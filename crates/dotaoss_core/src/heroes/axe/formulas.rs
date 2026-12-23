//! Pure formulas for Axe's abilities and innate.

use dotaoss_proto::Fixed;

use super::numbers::{CULLING_BLADE_ARMOR_PER_STACK_MILLI, ONE_MAN_ARMY_ARMOR_PCT};

/// The Strength One Man Army makes of total armor (`50%`); armor below zero takes Strength away
/// (Dota 7.42a, build 7029: -5.5 armor leaves 41.2 Strength at 38.45).
pub const fn one_man_army_strength(total_armor: Fixed) -> Fixed {
    Fixed {
        raw: (total_armor.raw as i64 * ONE_MAN_ARMY_ARMOR_PCT as i64 / 100) as i32,
    }
}

/// Permanent bonus armor from `stacks` Culling Blade hero kills at 0-based `ult_level`.
pub const fn culling_blade_armor_bonus(stacks: u32, ult_level: usize) -> Fixed {
    if stacks == 0 {
        return Fixed::ZERO;
    }
    let idx = if ult_level < CULLING_BLADE_ARMOR_PER_STACK_MILLI.len() {
        ult_level
    } else {
        CULLING_BLADE_ARMOR_PER_STACK_MILLI.len() - 1
    };
    let milli = CULLING_BLADE_ARMOR_PER_STACK_MILLI[idx] as i64;
    let raw = stacks as i64 * milli * (Fixed::ONE.raw as i64) / 1000;
    Fixed {
        raw: if raw > i32::MAX as i64 {
            i32::MAX
        } else {
            raw as i32
        },
    }
}
