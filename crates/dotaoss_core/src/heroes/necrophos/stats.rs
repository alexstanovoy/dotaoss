//! What Necrophos's effects do to stats.

use super::data::NECROLYTE_GHOST_SHROUD_V as GHOST_SHROUD;
use crate::{Buff, EffectStat, Laying, Stat};

/// The slow of the enemies around a Ghost Shroud, which the shroud keeps as it is cast.
pub fn ghost_shroud_aura_buff(laying: &Laying<'_>) -> Buff {
    Buff::flat(&[(
        Stat::MovePct,
        -laying.kept_or(0, &GHOST_SHROUD.movement_speed),
    )])
}

/// [`ghost_shroud_aura_buff`] as a recording re-derives it.
pub fn ghost_shroud_aura(laying: &Laying<'_>) -> EffectStat {
    EffectStat::of_buff(&ghost_shroud_aura_buff(laying))
}
