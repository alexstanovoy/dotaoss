//! What Underlord's effects do to stats.

use super::data::{
    ABYSSAL_UNDERLORD_ATROPHY_AURA_V as ATROPHY_AURA,
    ABYSSAL_UNDERLORD_PIT_OF_MALICE_V as PIT_OF_MALICE, ABYSSAL_UNDERLORD_RAID_BOSS_V as RAID_BOSS,
};
use crate::{EffectStat, Laying, StatDelta, percent_to_bp};

/// Pit of Malice's slow.
pub fn pit_of_malice_slow(laying: &Laying<'_>) -> EffectStat {
    EffectStat::of(StatDelta {
        move_speed_bp: percent_to_bp(-(laying.int(&PIT_OF_MALICE.speed_bonus).abs() as i16)),
        ..StatDelta::ZERO
    })
}

/// Atrophy Aura's cut of its victims' attack damage.
pub fn atrophy_aura_debuff(laying: &Laying<'_>) -> EffectStat {
    EffectStat::of(StatDelta {
        damage_bp: -percent_to_bp(laying.int(&ATROPHY_AURA.damage_reduction_pct).abs() as i16),
        ..StatDelta::ZERO
    })
}

/// Atrophy Aura's bonus damage: one point a stack, gathered from the units dying near Underlord.
pub fn atrophy_aura_damage(laying: &Laying<'_>) -> EffectStat {
    EffectStat::of(StatDelta {
        damage: laying.stacks.min(i16::MAX as u16) as i16,
        ..StatDelta::ZERO
    })
}

/// Raid Boss's haste: Dark Portal's raids count as its multiplier of stacks.
pub fn raid_boss_buff(laying: &Laying<'_>) -> EffectStat {
    let milli = i64::from(laying.value(&RAID_BOSS.bonus_ms).0);
    EffectStat::of(StatDelta {
        move_speed_bp: percent_to_bp((milli * i64::from(laying.stacks) / 1000) as i16),
        ..StatDelta::ZERO
    })
}
