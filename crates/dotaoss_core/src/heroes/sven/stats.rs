//! What Sven's effects do to stats.

use super::data::{SVEN_GODS_STRENGTH_V as GODS_STRENGTH, SVEN_WARCRY_V as WARCRY};
use crate::{Buff, EffectStat, Laying, Stat};

/// Warcry's armor and haste.
pub fn warcry_buff(laying: &Laying<'_>) -> Buff {
    Buff::flat(&[
        (Stat::Armor, laying.int(&WARCRY.bonus_armor)),
        (Stat::MovePct, laying.int(&WARCRY.movespeed)),
    ])
}

/// [`warcry_buff`] as a recording re-derives it.
pub fn warcry(laying: &Laying<'_>) -> EffectStat {
    EffectStat::of_buff(&warcry_buff(laying))
}

/// God's Strength's share of attack damage and its slow resistance.
pub fn gods_strength_buff(laying: &Laying<'_>) -> Buff {
    Buff::flat(&[
        (
            Stat::DamagePct,
            laying.int(&GODS_STRENGTH.gods_strength_damage),
        ),
        (
            Stat::SlowResistPct,
            laying.int(&GODS_STRENGTH.bonus_slow_resistance),
        ),
    ])
}

/// [`gods_strength_buff`] as a recording re-derives it.
pub fn gods_strength(laying: &Laying<'_>) -> EffectStat {
    EffectStat::of_buff(&gods_strength_buff(laying))
}
