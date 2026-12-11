//! What Broodmother's effects do to stats.

use super::data::{
    BROODMOTHER_INCAPACITATING_BITE_V as INCAPACITATING_BITE,
    BROODMOTHER_INSATIABLE_HUNGER_V as INSATIABLE_HUNGER,
    BROODMOTHER_SPAWN_SPIDERLINGS_V as SPAWN_SPIDERLINGS, BROODMOTHER_SPIN_WEB_V as SPIN_WEB,
};
use crate::{EffectStat, Laying, StatDelta};

/// Spiderling Poison Sting's slow by Spawn Spiderlings' rank (`broodmother_poison_sting`).
const POISON_STING_SLOW: [i16; 3] = [-6, -8, -10];

/// Insatiable Hunger's damage as it is cast; the Shard grows it as it lasts.
pub fn insatiable_hunger(laying: &Laying<'_>) -> EffectStat {
    EffectStat::of(StatDelta {
        damage_pct: laying.int(&INSATIABLE_HUNGER.bonus_damage) as i16,
        ..StatDelta::ZERO
    })
}

/// Spin Web's haste and health regeneration.
pub fn spin_web(laying: &Laying<'_>) -> EffectStat {
    EffectStat::of(StatDelta {
        move_speed_pct: laying.int(&SPIN_WEB.bonus_movespeed) as i16,
        hp_regen_tenths: (laying.int(&SPIN_WEB.health_regen) * 10) as i16,
        ..StatDelta::ZERO
    })
}

/// Incapacitating Bite's slow and miss chance.
pub fn incapacitating_bite(laying: &Laying<'_>) -> EffectStat {
    EffectStat::of(StatDelta {
        move_speed_pct: laying.int(&INCAPACITATING_BITE.bonus_movespeed) as i16,
        evasion_pct: -(laying.int(&INCAPACITATING_BITE.miss_chance) as i16),
        ..StatDelta::ZERO
    })
}

/// Spawn Spiderlings' slow.
pub fn spawn_spiderlings_slow(laying: &Laying<'_>) -> EffectStat {
    EffectStat::of(StatDelta {
        move_speed_pct: -(laying.int(&SPAWN_SPIDERLINGS.movement_speed) as i16),
        ..StatDelta::ZERO
    })
}

/// A Spiderling's Poison Sting: its slow by the rank of the Spawn Spiderlings that made it.
pub fn spiderling_poison_sting(laying: &Laying<'_>) -> EffectStat {
    EffectStat::of(StatDelta {
        move_speed_pct: POISON_STING_SLOW[laying.rank.min(POISON_STING_SLOW.len() - 1)],
        ..StatDelta::ZERO
    })
}
