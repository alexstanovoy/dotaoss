//! What Death Prophet's effects do to stats.

use super::data::DEATH_PROPHET_CARRION_SWARM_V as CRYPT_SWARM;
use crate::{Buff, EffectStat, Laying, Stat, StatDelta, stat_points};

/// The Shard's slow of Crypt Swarm, which the wave keeps as it is cast.
pub fn crypt_swarm_slow_buff(laying: &Laying<'_>) -> Buff {
    Buff::flat(&[(
        Stat::MovePct,
        -laying.kept_or(0, &CRYPT_SWARM.slow_movement_pct),
    )])
}

/// [`crypt_swarm_slow_buff`] as a recording re-derives it.
pub fn crypt_swarm_slow(laying: &Laying<'_>) -> EffectStat {
    EffectStat::of_buff(&crypt_swarm_slow_buff(laying))
}

/// The attack speed Death Prophet steals across her active Spirit Siphons.
pub fn spirit_siphon(laying: &Laying<'_>) -> EffectStat {
    let stolen = laying.kept(0).unwrap_or(0);
    EffectStat::of(StatDelta {
        attack_speed: stat_points(stolen),
        ..StatDelta::ZERO
    })
}
