//! What Ringmaster's effects do to stats.

use super::data::{
    RINGMASTER_IMPALEMENT_V as IMPALEMENT, RINGMASTER_SPOTLIGHT_V as SPOTLIGHT,
    RINGMASTER_STRONGMAN_TONIC_V as STRONGMAN_TONIC,
    RINGMASTER_TAME_THE_BEASTS_V as TAME_THE_BEASTS, RINGMASTER_THE_BOX_V as THE_BOX,
    RINGMASTER_WHEEL_V as WHEEL, RINGMASTER_WHOOPEE_CUSHION_V as WHOOPEE_CUSHION,
};
use crate::{EffectStat, Laying, StatDelta, percent_to_bp};

/// The magic resistance Tame the Beasts gives its channeler.
pub fn whip_channel(laying: &Laying<'_>) -> EffectStat {
    EffectStat::of(StatDelta {
        magic_resist_pct: laying.int(&TAME_THE_BEASTS.magic_resist) as i16,
        ..StatDelta::ZERO
    })
}

/// The speed, magic resistance, and slow resistance Escape Act gives the ally it hides.
pub fn escape_act(laying: &Laying<'_>) -> EffectStat {
    EffectStat {
        slow_resist_bp: percent_to_bp(laying.int(&THE_BOX.slow_resist) as i16),
        ..EffectStat::of(StatDelta {
            move_speed_bp: percent_to_bp(laying.int(&THE_BOX.move_speed) as i16),
            magic_resist_pct: laying.int(&THE_BOX.magic_resist) as i16,
            ..StatDelta::ZERO
        })
    }
}

/// The slow Impalement Arts lays.
pub fn impalement_slow(laying: &Laying<'_>) -> EffectStat {
    EffectStat::of(StatDelta {
        move_speed_bp: percent_to_bp(-(laying.int(&IMPALEMENT.slow_percent) as i16)),
        ..StatDelta::ZERO
    })
}

/// The chance to miss the Spotlight gives whoever it lights.
pub fn spotlight_debuff(laying: &Laying<'_>) -> EffectStat {
    EffectStat::of(StatDelta {
        evasion_pct: -(laying.int(&SPOTLIGHT.miss_chance) as i16),
        ..StatDelta::ZERO
    })
}

/// The slow the Wheel of Wonder's aura lays.
pub fn wheel_slow(laying: &Laying<'_>) -> EffectStat {
    EffectStat::of(StatDelta {
        move_speed_bp: percent_to_bp(laying.int(&WHEEL.aura_slow) as i16),
        ..StatDelta::ZERO
    })
}

/// The strength a Strongman Tonic gives: a base and a share for every level its caster holds.
pub fn strongman_tonic(laying: &Laying<'_>) -> EffectStat {
    let strength = laying.int(&STRONGMAN_TONIC.strength_bonus_base)
        + laying.int(&STRONGMAN_TONIC.strength_bonus_per_level) * laying.caster_level;
    EffectStat::of(StatDelta {
        str_tenths: (strength * 10) as i16,
        ..StatDelta::ZERO
    })
}

/// The slow of the cloud the Whoopee Cushion leaves.
pub fn whoopee_cushion_slow(laying: &Laying<'_>) -> EffectStat {
    EffectStat::of(StatDelta {
        move_speed_bp: percent_to_bp(laying.int(&WHOOPEE_CUSHION.fart_cloud_slow) as i16),
        ..StatDelta::ZERO
    })
}
