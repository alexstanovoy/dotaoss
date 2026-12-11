//! What Juggernaut's effects do to stats.

use super::data::JUGGERNAUT_BLADEFORM_V as BLADEFORM;
use bota_proto::Fixed;

use crate::{EffectStat, Laying, StatDelta};

/// What Bladeform's stacks give: haste, and a share of the wearer's base agility that grows
/// with its level, which the script gives as the share of every stack. Laying a single stack
/// gives the change of one; the lingering stacks hold the sum.
pub fn bladeform(laying: &Laying<'_>) -> EffectStat {
    let stacks = i32::from(laying.stacks);
    let share_milli = laying.value(&BLADEFORM.agi_bonus_pct_per_stack).0 * stacks;
    EffectStat {
        delta: StatDelta {
            move_speed_pct: (laying.int(&BLADEFORM.movement_speed_pct_per_stack) * stacks)
                .clamp(0, i32::from(i16::MAX)) as i16,
            ..StatDelta::ZERO
        },
        agility: laying.wearer_base_agility * Fixed::from_ratio(share_milli, 100_000),
        ..EffectStat::ZERO
    }
}
