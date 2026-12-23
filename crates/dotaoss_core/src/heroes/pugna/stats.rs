//! What Pugna's effects do to stats.

use super::data::PUGNA_DECREPIFY_V as DECREPIFY;
use crate::{EffectStat, Laying, StatDelta, percent_to_bp};

/// What Decrepify does to an enemy: the magic damage it takes, and its speed.
pub fn decrepify(laying: &Laying<'_>) -> EffectStat {
    EffectStat::of(StatDelta {
        magic_resist_pct: laying.int(&DECREPIFY.bonus_spell_damage_pct) as i16,
        move_speed_bp: percent_to_bp(laying.int(&DECREPIFY.bonus_movement_speed) as i16),
        ..StatDelta::ZERO
    })
}

/// What Decrepify does to an ally: the healing it receives and gives, and its speed.
pub fn decrepify_ally(laying: &Laying<'_>) -> EffectStat {
    let heal_amp = laying.int(&DECREPIFY.bonus_heal_amp_pct_allies) as i16;
    EffectStat::of(StatDelta {
        heal_amp_pct: heal_amp,
        outgoing_heal_amp_pct: heal_amp,
        move_speed_bp: percent_to_bp(laying.int(&DECREPIFY.bonus_movement_speed_allies) as i16),
        ..StatDelta::ZERO
    })
}
