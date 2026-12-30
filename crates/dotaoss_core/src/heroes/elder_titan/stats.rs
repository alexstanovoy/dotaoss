//! What Elder Titan's effects do to stats.

use super::data::{
    ELDER_TITAN_ANCESTRAL_SPIRIT_V as ANCESTRAL_SPIRIT,
    ELDER_TITAN_EARTH_SPLITTER_V as EARTH_SPLITTER, ELDER_TITAN_NATURAL_ORDER_V as NATURAL_ORDER,
};
use crate::{EffectStat, Laying, StatDelta, percent_to_bp};

/// What Astral Spirit's return gives Elder Titan for the units it struck: damage, armor and a
/// haste in basis points, each a sum over the creeps and the heroes. The laying keeps how many
/// of each, creeps first.
pub fn ancestral_spirit_buff(laying: &Laying<'_>) -> EffectStat {
    let creeps = laying.kept(0).unwrap_or(0);
    let heroes = laying.kept(1).unwrap_or(0);
    let damage = (creeps * laying.int(&ANCESTRAL_SPIRIT.damage_creeps)
        + heroes * laying.int(&ANCESTRAL_SPIRIT.damage_heroes))
    .clamp(0, i32::from(i16::MAX)) as i16;
    let haste_milli = i64::from(creeps)
        * i64::from(laying.value(&ANCESTRAL_SPIRIT.move_pct_creeps).0)
        + i64::from(heroes) * i64::from(laying.value(&ANCESTRAL_SPIRIT.move_pct_heroes).0);
    let haste_cap = laying.int(&ANCESTRAL_SPIRIT.move_pct_cap).max(0);
    let armor_milli = i64::from(creeps) * i64::from(laying.value(&ANCESTRAL_SPIRIT.armor_creeps).0)
        + i64::from(heroes) * i64::from(laying.value(&ANCESTRAL_SPIRIT.armor_heroes).0);
    EffectStat::of(StatDelta {
        damage,
        armor_tenths: (armor_milli / 100).clamp(0, i64::from(i16::MAX)) as i16,
        move_speed_bp: (haste_milli / 10).clamp(0, i64::from(haste_cap) * 100) as i32,
        ..StatDelta::ZERO
    })
}

/// The magic resistance Astral Spirit's Scepter immunity gives.
pub fn ancestral_spirit_immunity(laying: &Laying<'_>) -> EffectStat {
    EffectStat::of(StatDelta {
        magic_resist_pct: laying.int(&ANCESTRAL_SPIRIT.immunity_resist).clamp(0, 100) as i16,
        ..StatDelta::ZERO
    })
}

/// Earth Splitter's slow.
pub fn earth_splitter(laying: &Laying<'_>) -> EffectStat {
    EffectStat::of(StatDelta {
        move_speed_bp: percent_to_bp(-(laying.int(&EARTH_SPLITTER.slow_pct).clamp(0, 100) as i16)),
        ..StatDelta::ZERO
    })
}

/// Natural Order's base armor reduction percentage for tooltip projection.
pub fn natural_order_armor(laying: &Laying<'_>) -> EffectStat {
    EffectStat::of(StatDelta {
        total_armor_pct: -(laying.int(&NATURAL_ORDER.armor_reduction_pct).clamp(0, 100) as i16),
        ..StatDelta::ZERO
    })
}

/// Natural Order's base magic resistance reduction percentage for tooltip projection.
pub fn natural_order_magic_resist(laying: &Laying<'_>) -> EffectStat {
    EffectStat::of(StatDelta {
        magic_resist_pct: -(laying
            .int(&NATURAL_ORDER.magic_resistance_pct)
            .clamp(0, 100) as i16),
        ..StatDelta::ZERO
    })
}
