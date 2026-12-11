//! What Obsidian Destroyer's effects do to stats.

use super::data::OBSIDIAN_DESTROYER_ASTRAL_IMPRISONMENT_V as ASTRAL_IMPRISONMENT;
use crate::effect_stat::effect_forms;
use crate::{EffectStat, Laying, StatDelta};

effect_forms! {
    /// A prison around an enemy, who is held still, or around an ally, whom the Shard lets move
    /// at a share of its speed.
    PrisonForm {
        Enemy,
        Ally,
    }
}

/// The slow of a prisoner the Shard lets move: whatever its speed falls short of the share.
pub fn astral_imprisonment_prison(laying: &Laying<'_>) -> EffectStat {
    EffectStat::of(match laying.form::<PrisonForm>() {
        PrisonForm::Enemy => StatDelta::ZERO,
        PrisonForm::Ally => StatDelta {
            move_speed_pct: -(100 - laying.int(&ASTRAL_IMPRISONMENT.allied_movement_speed_pct))
                .clamp(0, 100) as i16,
            ..StatDelta::ZERO
        },
    })
}
