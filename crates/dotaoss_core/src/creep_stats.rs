//! What the effects lane creeps wear do to their stats: the early-wave pace of the side lanes,
//! Dota's `modifier_creep_haste` on the safe lane's creeps and `modifier_creep_slow` on the
//! offlane's.

use crate::{EffectStat, Laying, StatDelta, percent_to_bp, rules};

/// Flagbearer Inspiration Aura: health regeneration and magic resistance per upgrade step.
pub fn flagbearer_inspiration(laying: &Laying<'_>) -> EffectStat {
    let steps = laying
        .rank
        .min(rules::FLAGBEARER_AURA_MAGIC_RESIST_CAP as usize) as i32;
    let magic_resist_pct = (rules::FLAGBEARER_AURA_MAGIC_RESIST_PCT * steps) as i16;
    EffectStat::of(StatDelta {
        hp_regen_hundredths: rules::FLAGBEARER_AURA_REGEN,
        magic_resist_pct,
        ..StatDelta::ZERO
    })
}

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
    fn flagbearer_inspiration_grants_regen_and_magic_resistance() {
        let base = effect_stat(EffectId::INSPIRED, &Laying::unbonused(0)).expect("a table");
        assert_eq!(base.delta.hp_regen_hundredths, rules::FLAGBEARER_AURA_REGEN);
        assert_eq!(base.delta.magic_resist_pct, 0);
        let upgraded = effect_stat(EffectId::INSPIRED, &Laying::unbonused(1)).expect("a table");
        assert_eq!(
            i32::from(upgraded.delta.magic_resist_pct),
            rules::FLAGBEARER_AURA_MAGIC_RESIST_PCT
        );
    }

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
