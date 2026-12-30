//! What Lina's effects do to stats.

use super::data::{LINA_FIERY_SOUL_V as FIERY_SOUL, LINA_FLAME_CLOAK_V as FLAME_CLOAK};
use crate::{EffectStat, Laying, StatDelta};

/// Fiery Soul's per-stack attack speed and movement speed bonus.
pub fn fiery_soul(laying: &Laying<'_>) -> EffectStat {
    EffectStat::of(StatDelta {
        attack_speed: laying.int(&FIERY_SOUL.fiery_soul_attack_speed_bonus) as i16,
        move_speed_bp: laying.value(&FIERY_SOUL.fiery_soul_move_speed_bonus).raw() / 10,
        ..StatDelta::ZERO
    })
}

/// Flame Cloak's magic resistance and spell amplification.
pub fn flame_cloak(laying: &Laying<'_>) -> EffectStat {
    EffectStat::of(StatDelta {
        magic_resist_pct: laying.int(&FLAME_CLOAK.magic_resistance) as i16,
        spell_amp_pct: laying.int(&FLAME_CLOAK.spell_amp) as i16,
        ..StatDelta::ZERO
    })
}
