//! What Techies's effects do to stats.

use super::data::{
    TECHIES_LAND_MINES_V as LAND_MINES, TECHIES_REACTIVE_TAZER_V as REACTIVE_TAZER,
    TECHIES_STICKY_BOMB_V as STICKY_BOMB,
};
use crate::{EffectStat, Laying, StatDelta, percent_to_bp};

/// The speed Reactive Tazer gives.
pub fn reactive_tazer(laying: &Laying<'_>) -> EffectStat {
    EffectStat::of(StatDelta {
        move_speed_bp: percent_to_bp(laying.int(&REACTIVE_TAZER.bonus_ms) as i16),
        ..StatDelta::ZERO
    })
}

/// The slow of a Sticky Bomb that has latched.
pub fn sticky_bomb_slow(laying: &Laying<'_>) -> EffectStat {
    EffectStat::of(StatDelta {
        move_speed_bp: percent_to_bp(-(laying.int(&STICKY_BOMB.slow) as i16)),
        ..StatDelta::ZERO
    })
}

/// The slow of the blast of a Sticky Bomb.
pub fn sticky_bomb_slow_secondary(laying: &Laying<'_>) -> EffectStat {
    EffectStat::of(StatDelta {
        move_speed_bp: percent_to_bp(-(laying.int(&STICKY_BOMB.secondary_slow) as i16)),
        ..StatDelta::ZERO
    })
}

/// The magic resistance the burn of a Proximity Mine takes.
pub fn proximity_mine_burn(laying: &Laying<'_>) -> EffectStat {
    EffectStat::of(StatDelta {
        magic_resist_pct: -(laying.int(&LAND_MINES.mres_reduction) as i16),
        ..StatDelta::ZERO
    })
}
