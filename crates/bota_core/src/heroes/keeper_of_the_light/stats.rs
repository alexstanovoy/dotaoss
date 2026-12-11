//! What Keeper of the Light's effects do to stats.

use super::data::{
    KEEPER_OF_THE_LIGHT_BLINDING_LIGHT_V as BLINDING_LIGHT,
    KEEPER_OF_THE_LIGHT_RADIANT_BIND_V as RADIANT_BIND,
    KEEPER_OF_THE_LIGHT_SPIRIT_FORM_V as SPIRIT_FORM,
};
use crate::{EffectStat, Laying, StatDelta};

/// Blinding Light's miss chance.
pub fn blinding_light(laying: &Laying<'_>) -> EffectStat {
    EffectStat::of(StatDelta {
        evasion_pct: -(laying.int(&BLINDING_LIGHT.miss_rate).clamp(0, 100) as i16),
        ..StatDelta::ZERO
    })
}

/// Solar Bind's cut of magic resistance. Its slow, which deepens with the distance the wearer
/// moves, is the world's.
pub fn solar_bind(laying: &Laying<'_>) -> EffectStat {
    EffectStat::of(StatDelta {
        magic_resist_pct: -(laying.int(&RADIANT_BIND.magic_resistance).clamp(0, 100) as i16),
        ..StatDelta::ZERO
    })
}

/// The reach Spirit Form gives.
pub fn spirit_form(laying: &Laying<'_>) -> EffectStat {
    EffectStat::of(StatDelta {
        cast_range: laying.int(&SPIRIT_FORM.cast_range) as i16,
        ..StatDelta::ZERO
    })
}
