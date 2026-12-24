//! What Riki's effects do to stats.

use super::data::{
    RIKI_BLINK_STRIKE_V as BLINK_STRIKE, RIKI_SMOKE_SCREEN_V as SMOKE_SCREEN,
    RIKI_TRICKS_OF_THE_TRADE_V as TRICKS_OF_THE_TRADE,
};
use crate::{Buff, EffectStat, Laying, Stat, StatDelta};

/// The armor Smoke Screen takes.
pub fn smoke_screen(laying: &Laying<'_>) -> EffectStat {
    EffectStat::of(StatDelta {
        armor_tenths: -(laying.int(&SMOKE_SCREEN.armor_reduction).max(0) * 10) as i16,
        ..StatDelta::ZERO
    })
}

/// Blink Strike's slow.
pub fn blink_strike_slow_buff(laying: &Laying<'_>) -> Buff {
    Buff::flat(&[(Stat::MovePct, -laying.int(&BLINK_STRIKE.slow_pct_tooltip))])
}

/// [`blink_strike_slow_buff`] as a recording re-derives it.
pub fn blink_strike_slow(laying: &Laying<'_>) -> EffectStat {
    EffectStat::of_buff(&blink_strike_slow_buff(laying))
}

/// The Scepter's haste of the ally Riki hides in.
pub fn tricks_of_the_trade_ally_buff(laying: &Laying<'_>) -> Buff {
    Buff::flat(&[(
        Stat::MovePct,
        laying.int(&TRICKS_OF_THE_TRADE.scepter_movespeed),
    )])
}

/// [`tricks_of_the_trade_ally_buff`] as a recording re-derives it.
pub fn tricks_of_the_trade_ally(laying: &Laying<'_>) -> EffectStat {
    EffectStat::of_buff(&tricks_of_the_trade_ally_buff(laying))
}
