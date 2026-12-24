//! What Sniper's effects do to stats.

use super::data::{
    SNIPER_CONCUSSIVE_GRENADE_V as GRENADE, SNIPER_HEADSHOT_V as HEADSHOT,
    SNIPER_SHRAPNEL_V as SHRAPNEL, SNIPER_TAKE_AIM_V as TAKE_AIM,
};
use crate::{Buff, EffectStat, Laying, Stat};

/// Shrapnel's slow of whoever stands in it.
pub fn shrapnel_slow_buff(laying: &Laying<'_>) -> Buff {
    Buff::flat(&[(Stat::MovePct, laying.int(&SHRAPNEL.slow_movement_speed))])
}

/// [`shrapnel_slow_buff`] as a recording re-derives it.
pub fn shrapnel_slow(laying: &Laying<'_>) -> EffectStat {
    EffectStat::of_buff(&shrapnel_slow_buff(laying))
}

/// Headshot's slow of movement and attacks.
pub fn headshot_slow_buff(laying: &Laying<'_>) -> Buff {
    let slow = laying.int(&HEADSHOT.slow);
    Buff::flat(&[(Stat::MovePct, slow), (Stat::AttackSpeed, slow)])
}

/// [`headshot_slow_buff`] as a recording re-derives it.
pub fn headshot_slow(laying: &Laying<'_>) -> EffectStat {
    EffectStat::of_buff(&headshot_slow_buff(laying))
}

/// Take Aim while it is active: range, sight and the talent's attack speed, for his own slow.
pub fn take_aim_buff(laying: &Laying<'_>) -> Buff {
    Buff::flat(&[
        (
            Stat::AttackRange,
            laying.int(&TAKE_AIM.active_attack_range_bonus),
        ),
        (Stat::Vision, laying.int(&TAKE_AIM.bonus_vision)),
        (Stat::MovePct, -laying.int(&TAKE_AIM.slow)),
        (Stat::AttackSpeed, laying.int(&TAKE_AIM.attack_speed)),
    ])
}

/// [`take_aim_buff`] as a recording re-derives it.
pub fn take_aim(laying: &Laying<'_>) -> EffectStat {
    EffectStat::of_buff(&take_aim_buff(laying))
}

/// Concussive Grenade's slow.
pub fn concussive_grenade_slow_buff(laying: &Laying<'_>) -> Buff {
    Buff::flat(&[(Stat::MovePct, -laying.int(&GRENADE.slow))])
}

/// [`concussive_grenade_slow_buff`] as a recording re-derives it.
pub fn concussive_grenade_slow(laying: &Laying<'_>) -> EffectStat {
    EffectStat::of_buff(&concussive_grenade_slow_buff(laying))
}
