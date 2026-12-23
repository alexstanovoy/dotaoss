//! What Axe's effects do to stats.

use super::formulas::{culling_blade_armor_bonus, one_man_army_strength};
use crate::{EffectStat, Laying, StatDelta};

/// The armor one hero culled is worth for good, at the rank of the blade that culled it.
pub fn culling_blade_permanent(laying: &Laying<'_>) -> EffectStat {
    EffectStat::of(StatDelta {
        armor_tenths: culling_blade_armor_bonus(laying.rank),
        ..StatDelta::ZERO
    })
}

/// The Strength One Man Army gives as a share of its wearer's armor, whole for as long as it is on
/// him: Dota 7.42a (build 7029) keeps it whole through the linger after an ally comes near.
pub fn one_man_army(laying: &Laying<'_>) -> EffectStat {
    EffectStat {
        strength: one_man_army_strength(laying.wearer_armor),
        ..EffectStat::ZERO
    }
}
