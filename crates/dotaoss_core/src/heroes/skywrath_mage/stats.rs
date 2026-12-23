//! What Skywrath Mage's effects do to stats.

use super::data::{
    SKYWRATH_MAGE_ANCIENT_SEAL_V as ANCIENT_SEAL,
    SKYWRATH_MAGE_CONCUSSIVE_SHOT_V as CONCUSSIVE_SHOT,
    SKYWRATH_MAGE_SHIELD_OF_THE_SCION_V as SHIELD_OF_THE_SCION,
};
use crate::{EffectStat, Laying, StatDelta, percent_to_bp};

/// The slow of a Concussive Shot.
pub fn concussive_shot_slow(laying: &Laying<'_>) -> EffectStat {
    EffectStat::of(StatDelta {
        move_speed_bp: percent_to_bp(-(laying.int(&CONCUSSIVE_SHOT.movement_speed_pct) as i16)),
        ..StatDelta::ZERO
    })
}

/// The magic resistance an Ancient Seal takes from a hero.
pub fn ancient_seal(laying: &Laying<'_>) -> EffectStat {
    EffectStat::of(StatDelta {
        magic_resist_pct: laying.int(&ANCIENT_SEAL.resist_debuff) as i16,
        ..StatDelta::ZERO
    })
}

/// The intelligence a Shield of the Scion stack gives (the laying's stacks).
pub fn shield_of_the_scion_stack(laying: &Laying<'_>) -> EffectStat {
    EffectStat::of(
        StatDelta {
            int_tenths: (laying.int(&SHIELD_OF_THE_SCION.bonus_intelligence) * 10) as i16,
            ..StatDelta::ZERO
        }
        .scaled(laying.stacks),
    )
}
