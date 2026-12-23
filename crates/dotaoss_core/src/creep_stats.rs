//! What the effects lane creeps wear do to their stats: the early-wave pace of the side lanes,
//! Dota's `modifier_creep_haste` on the safe lane's creeps and `modifier_creep_slow` on the
//! offlane's.

use crate::{EffectStat, Laying, StatDelta, percent_to_bp, rules};

/// A safe lane's creeps of the early waves: faster.
pub fn creep_haste(_laying: &Laying<'_>) -> EffectStat {
    EffectStat::of(StatDelta {
        move_speed_bp: percent_to_bp(rules::EARLY_CREEP_SAFE_HASTE_PCT.max(0) as i16),
        ..StatDelta::ZERO
    })
}

/// An offlane's creeps of the early waves: slower.
pub fn creep_slow(_laying: &Laying<'_>) -> EffectStat {
    EffectStat::of(StatDelta {
        move_speed_bp: percent_to_bp(-(rules::EARLY_CREEP_OFFLANE_SLOW_PCT.clamp(0, 100) as i16)),
        ..StatDelta::ZERO
    })
}

#[cfg(test)]
mod tests {
    use dotaoss_proto::EffectId;

    use crate::{Laying, effect_stat, rules};

    #[test]
    fn a_safe_lanes_early_creeps_are_hasted_by_the_rule() {
        let stat = effect_stat(EffectId::CREEP_HASTE, &Laying::unbonused(0)).expect("a table");
        assert_eq!(
            i32::from(stat.delta.move_speed_pct()),
            rules::EARLY_CREEP_SAFE_HASTE_PCT
        );
    }

    #[test]
    fn an_offlanes_early_creeps_are_slowed_by_the_rule() {
        let stat = effect_stat(EffectId::CREEP_SLOW, &Laying::unbonused(0)).expect("a table");
        assert_eq!(
            i32::from(stat.delta.move_speed_pct()),
            -rules::EARLY_CREEP_OFFLANE_SLOW_PCT
        );
    }
}
