//! What Obsidian Destroyer's effects do to stats.

use super::data::OBSIDIAN_DESTROYER_ASTRAL_IMPRISONMENT_V as ASTRAL_IMPRISONMENT;
use crate::effect_stat::effect_forms;
use crate::{EffectStat, Laying, StatDelta, percent_to_bp};

effect_forms! {
    /// A prison around an enemy, who is held still, or around an ally, whom the Shard lets move
    /// at a share of its speed.
    PrisonForm {
        Enemy,
        Ally,
    }
}

/// The slow of a prisoner: an enemy (or an ally without Shard) is held at `0%` speed
/// (`-100%`, clamped to `MIN_MOVE_SPEED = 100`); a Shard-upgraded ally moves at
/// `allied_movement_speed_pct%`.
pub fn astral_imprisonment_prison(laying: &Laying<'_>) -> EffectStat {
    let share = match laying.form::<PrisonForm>() {
        PrisonForm::Enemy => 0,
        PrisonForm::Ally => laying.int(&ASTRAL_IMPRISONMENT.allied_movement_speed_pct),
    };
    EffectStat::of(StatDelta {
        move_speed_bp: percent_to_bp(-(100 - share).clamp(0, 100) as i16),
        ..StatDelta::ZERO
    })
}
