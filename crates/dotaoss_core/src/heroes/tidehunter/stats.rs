//! What Tidehunter's effects do to stats.

use super::data::{TIDEHUNTER_GUSH_V as GUSH, TIDEHUNTER_KRAKEN_SHELL_V as KRAKEN_SHELL};
use crate::{Buff, EffectStat, Laying, Stat};

/// Gush's slow and what it takes of armor, which the wave keeps as it is cast.
pub fn gush_buff(laying: &Laying<'_>) -> Buff {
    Buff::flat(&[
        (Stat::MovePct, laying.kept_or(0, &GUSH.movement_speed)),
        (Stat::Armor, -laying.kept_or(1, &GUSH.negative_armor)),
    ])
}

/// [`gush_buff`] as a recording re-derives it.
pub fn gush(laying: &Laying<'_>) -> EffectStat {
    EffectStat::of_buff(&gush_buff(laying))
}

/// What Kraken Shell's active costs Tidehunter in speed.
pub fn kraken_shell_boost_buff(laying: &Laying<'_>) -> Buff {
    Buff::flat(&[(
        Stat::MovePct,
        -laying.int(&KRAKEN_SHELL.active_move_speed_penalty_pct),
    )])
}

/// [`kraken_shell_boost_buff`] as a recording re-derives it.
pub fn kraken_shell_boost(laying: &Laying<'_>) -> EffectStat {
    EffectStat::of_buff(&kraken_shell_boost_buff(laying))
}
