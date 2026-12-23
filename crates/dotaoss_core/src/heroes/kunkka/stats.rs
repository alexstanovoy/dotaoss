//! What Kunkka's effects do to stats.

use super::data::{
    KUNKKA_ADMIRALS_RUM_V as ADMIRALS_RUM, KUNKKA_TIDEBRINGER_V as TIDEBRINGER,
    KUNKKA_TORRENT_V as TORRENT,
};
use crate::rules::NOMINAL_BP;
use crate::{EffectStat, Laying, StatDelta, percent_to_bp};

/// Torrent's slow: the script gives it as the number it is, negative.
pub fn torrent_slow(laying: &Laying<'_>) -> EffectStat {
    EffectStat::of(StatDelta {
        move_speed_bp: percent_to_bp(laying.int(&TORRENT.movespeed_bonus) as i16),
        ..StatDelta::ZERO
    })
}

/// Tidebringer's slow: the script gives it as the number it is, negative.
pub fn tidebringer_slow(laying: &Laying<'_>) -> EffectStat {
    EffectStat::of(StatDelta {
        move_speed_bp: percent_to_bp(laying.int(&TIDEBRINGER.movespeed_slow) as i16),
        ..StatDelta::ZERO
    })
}

/// What Admiral's Rum, and the rum the Ghostship hands out, soak and haste: the laying's stacks
/// are the rum factor, how many times the script's numbers the effect holds.
pub fn ghostship_rum_absorb(laying: &Laying<'_>) -> EffectStat {
    let factor = i32::from(laying.stacks);
    EffectStat::of(StatDelta {
        incoming_damage_bp: percent_to_bp(
            -((laying.int(&ADMIRALS_RUM.ghostship_absorb) * factor).clamp(0, 80) as i16),
        ),
        move_speed_bp: (laying.value(&ADMIRALS_RUM.movespeed_bonus).hundredths() * factor)
            .clamp(0, NOMINAL_BP),
        ..StatDelta::ZERO
    })
}
