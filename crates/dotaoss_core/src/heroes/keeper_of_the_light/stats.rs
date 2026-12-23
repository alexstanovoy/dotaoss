//! What Keeper of the Light's effects do to stats.

use super::data::{
    KEEPER_OF_THE_LIGHT_BLINDING_LIGHT_V as BLINDING_LIGHT,
    KEEPER_OF_THE_LIGHT_BRIGHT_SPEED_V as BRIGHT_SPEED,
    KEEPER_OF_THE_LIGHT_RADIANT_BIND_V as RADIANT_BIND,
    KEEPER_OF_THE_LIGHT_SPIRIT_FORM_V as SPIRIT_FORM,
    KEEPER_OF_THE_LIGHT_WILL_O_WISP_V as WILL_O_WISP,
};
use crate::{EffectStat, Laying, StatDelta};
use dotaoss_proto::Fixed;

/// Movement speed limit Will-O-Wisp imposes during hypnosis (`fixed_movement_speed` = 60,
/// Dota 7.42a build 6997), applied through [`crate::move_speed::effect_move_rule`].
pub const WILL_O_WISP_MOVE_SPEED: i32 = WILL_O_WISP.fixed_movement_speed.first().int();

/// The speed Bright Speed makes of intelligence: a point for every few of it, the last few begun
/// counted whole (Dota 7.42a, build 7029: 27.3 intelligence give 10).
pub fn bright_speed_pace(intelligence: Fixed) -> Fixed {
    let per_point = Fixed::from_int(BRIGHT_SPEED.intelligence_per_speed.first().int().max(1));
    let begun = i64::from(intelligence.raw.max(0)) + i64::from(per_point.raw) - 1;
    Fixed::from_int((begun / i64::from(per_point.raw)) as i32)
}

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
