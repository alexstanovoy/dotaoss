//! What Venomancer's effects do to stats.

use super::data::{
    VENOMANCER_NOXIOUS_PLAGUE_V as NOXIOUS_PLAGUE, VENOMANCER_VENOMOUS_GALE_V as VENOMOUS_GALE,
};
use crate::{EffectStat, Laying, StatDelta};

/// The slow of a Venomous Gale: the number its wave kept as it was cast, else the script's, which
/// the script gives negative.
pub fn venomous_gale(laying: &Laying<'_>) -> EffectStat {
    let slow = laying.kept_or(0, &VENOMOUS_GALE.movement_slow);
    EffectStat::of(StatDelta {
        move_speed_pct: slow.clamp(-100, 0) as i16,
        ..StatDelta::ZERO
    })
}

/// The slow and the magic resistance the plague on the one it first infects takes.
pub fn noxious_plague_primary(laying: &Laying<'_>) -> EffectStat {
    EffectStat::of(StatDelta {
        move_speed_pct: (-laying.int(&NOXIOUS_PLAGUE.movement_slow).clamp(0, 100)) as i16,
        magic_resist_pct: (-laying.int(&NOXIOUS_PLAGUE.mres_reduce).clamp(0, 100)) as i16,
        ..StatDelta::ZERO
    })
}
