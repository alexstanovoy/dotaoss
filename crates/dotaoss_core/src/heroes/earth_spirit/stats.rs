//! What Earth Spirit's effects do to stats.

use super::data::EARTH_SPIRIT_BOULDER_SMASH_V as BOULDER_SMASH;
use crate::{EffectStat, Laying, StatDelta, percent_to_bp};

/// Boulder Smash's slow.
pub fn boulder_smash_slow(laying: &Laying<'_>) -> EffectStat {
    EffectStat::of(StatDelta {
        move_speed_bp: percent_to_bp(-(laying.int(&BOULDER_SMASH.move_slow) as i16).abs()),
        ..StatDelta::ZERO
    })
}
