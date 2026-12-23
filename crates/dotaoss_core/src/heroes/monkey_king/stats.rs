//! What Monkey King's effects do to stats.

use super::data::{
    MONKEY_KING_JINGU_MASTERY_V as JINGU_MASTERY, MONKEY_KING_MISCHIEF_V as MISCHIEF,
    MONKEY_KING_PRIMAL_SPRING_V as PRIMAL_SPRING, MONKEY_KING_WUKONGS_COMMAND_V as WUKONGS_COMMAND,
};
use crate::{EffectStat, Laying, StatDelta, percent_to_bp};

/// The slow Primal Spring's landing leaves: its numbers as strong as the channel was, which the
/// laying holds as its stacks, in basis points.
pub fn primal_spring_slow(laying: &Laying<'_>) -> EffectStat {
    let channeled =
        i64::from(laying.int(&PRIMAL_SPRING.impact_movement_slow)) * i64::from(laying.stacks);
    EffectStat::of(StatDelta {
        move_speed_bp: percent_to_bp(-((channeled / 10_000).clamp(0, 100) as i16)),
        ..StatDelta::ZERO
    })
}

/// The damage Jingu Mastery's charges add to Monkey King's attacks.
pub fn jingu_mastery_buff(laying: &Laying<'_>) -> EffectStat {
    EffectStat::of(StatDelta {
        damage: laying.int(&JINGU_MASTERY.bonus_damage) as i16,
        ..StatDelta::ZERO
    })
}

/// The haste Monkey King has as a mischievous creature.
pub fn mischief_transform(laying: &Laying<'_>) -> EffectStat {
    EffectStat::of(StatDelta {
        move_speed_bp: percent_to_bp(laying.int(&MISCHIEF.movespeed).clamp(0, 100) as i16),
        ..StatDelta::ZERO
    })
}

/// The armor Wukong's Command gives Monkey King.
pub fn wukongs_command_buff(laying: &Laying<'_>) -> EffectStat {
    EffectStat::of(StatDelta {
        armor_tenths: (laying.int(&WUKONGS_COMMAND.bonus_armor) * 10) as i16,
        ..StatDelta::ZERO
    })
}
