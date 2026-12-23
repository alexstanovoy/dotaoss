//! What Phantom Lancer's effects do to stats.

use super::data::{
    PHANTOM_LANCER_JUXTAPOSE_V as JUXTAPOSE, PHANTOM_LANCER_PHANTOM_EDGE_V as PHANTOM_EDGE,
    PHANTOM_LANCER_SPIRIT_LANCE_V as SPIRIT_LANCE,
};
use crate::{EffectStat, Laying, StatDelta, percent_to_bp};

/// The slow of a Spirit Lance.
pub fn spirit_lance_slow(laying: &Laying<'_>) -> EffectStat {
    EffectStat::of(StatDelta {
        move_speed_bp: percent_to_bp(laying.int(&SPIRIT_LANCE.movement_speed_pct) as i16),
        ..StatDelta::ZERO
    })
}

/// The agility and evasion a Phantom Rush gives.
pub fn phantom_rush_boost(laying: &Laying<'_>) -> EffectStat {
    EffectStat::of(StatDelta {
        agi_tenths: (laying.int(&PHANTOM_EDGE.bonus_agility) * 10) as i16,
        evasion_pct: laying.int(&PHANTOM_EDGE.evasion) as i16,
        ..StatDelta::ZERO
    })
}

/// The haste Juxtapose's invisibility has.
pub fn juxtapose_invis(laying: &Laying<'_>) -> EffectStat {
    EffectStat::of(StatDelta {
        move_speed_bp: percent_to_bp(laying.int(&JUXTAPOSE.invis_movespeed) as i16),
        ..StatDelta::ZERO
    })
}
