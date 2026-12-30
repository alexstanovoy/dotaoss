//! What Earthshaker's effects do to stats.

use super::data::EARTHSHAKER_ENCHANT_TOTEM_V as ENCHANT_TOTEM;
use crate::{EffectStat, Laying, StatDelta, percent_to_bp, stat_points};

/// Enchant Totem's base damage multiplier and bonus melee attack range.
pub fn enchant_totem(laying: &Laying<'_>) -> EffectStat {
    EffectStat::of(StatDelta {
        damage_bp: percent_to_bp(laying.int(&ENCHANT_TOTEM.totem_damage_percentage) as i16),
        attack_range: stat_points(laying.int(&ENCHANT_TOTEM.bonus_attack_range)),
        ..StatDelta::ZERO
    })
}
