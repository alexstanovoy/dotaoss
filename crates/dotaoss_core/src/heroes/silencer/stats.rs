//! What Silencer's effects do to stats.

use super::data::SILENCER_CURSE_OF_THE_SILENT_V as CURSE_OF_THE_SILENT;
use crate::{EffectStat, Laying, StatDelta, percent_to_bp};

/// The slow Arcane Curse's burn lays.
pub fn arcane_curse(laying: &Laying<'_>) -> EffectStat {
    EffectStat::of(StatDelta {
        move_speed_bp: percent_to_bp(laying.int(&CURSE_OF_THE_SILENT.movespeed) as i16),
        ..StatDelta::ZERO
    })
}
