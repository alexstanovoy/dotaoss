//! What Spirit Breaker's effects do to stats.

use super::data::{
    SPIRIT_BREAKER_BULL_RUSH_V as BULL_RUSH, SPIRIT_BREAKER_BULLDOZE_V as BULLDOZE,
    SPIRIT_BREAKER_CHARGE_OF_DARKNESS_V as CHARGE_OF_DARKNESS,
    SPIRIT_BREAKER_GREATER_BASH_V as GREATER_BASH, SPIRIT_BREAKER_PLANAR_POCKET_V as PLANAR_POCKET,
};
use crate::effect_stat::effect_forms;
use crate::{EffectStat, Laying, StatDelta, percent_to_bp};

effect_forms! {
    /// What Empowering Haste's stun landed on, which sets how much speed it gives.
    BullRushForm {
        Hero,
        Creep,
    }
}

/// The speed Charge of Darkness gives, which rises from its least share of its most over its
/// windup. Its age's first number is the ticks since the charge began; the charge ends when it
/// reaches its target, so the second is not read.
pub fn charge_of_darkness(laying: &Laying<'_>) -> EffectStat {
    let most = laying.int(&CHARGE_OF_DARKNESS.movement_speed);
    let least_pct = laying.int(&CHARGE_OF_DARKNESS.min_movespeed_bonus_pct);
    let windup = laying
        .value(&CHARGE_OF_DARKNESS.windup_time)
        .secs()
        .ticks()
        .max(1);
    let elapsed = laying.age.0.min(windup) as i32;
    let pct = least_pct + (100 - least_pct) * elapsed / windup as i32;
    EffectStat::of(StatDelta {
        move_speed: (most * pct / 100) as i16,
        ..StatDelta::ZERO
    })
}

/// The speed and status resistance Bulldoze gives.
pub fn bulldoze(laying: &Laying<'_>) -> EffectStat {
    EffectStat::of(StatDelta {
        move_speed_bp: percent_to_bp(laying.int(&BULLDOZE.movement_speed) as i16),
        status_resist_pct: laying.int(&BULLDOZE.status_resistance) as i16,
        ..StatDelta::ZERO
    })
}

/// The speed a Greater Bash gives its owner.
pub fn greater_bash_speed(laying: &Laying<'_>) -> EffectStat {
    EffectStat::of(StatDelta {
        move_speed_bp: percent_to_bp(laying.int(&GREATER_BASH.bonus_movespeed_pct) as i16),
        ..StatDelta::ZERO
    })
}

/// The speed one Empowering Haste stack gives, by what the stun landed on.
pub fn bull_rush(laying: &Laying<'_>) -> EffectStat {
    let speed = match laying.form::<BullRushForm>() {
        BullRushForm::Hero => &BULL_RUSH.hero_movespeed_percent,
        BullRushForm::Creep => &BULL_RUSH.creep_movespeed_percent,
    };
    EffectStat::of(StatDelta {
        move_speed_bp: percent_to_bp(laying.int(speed) as i16),
        ..StatDelta::ZERO
    })
}

/// The magic resistance Planar Pocket gives.
pub fn planar_pocket(laying: &Laying<'_>) -> EffectStat {
    EffectStat::of(StatDelta {
        magic_resist_pct: laying.int(&PLANAR_POCKET.magic_resistance) as i16,
        ..StatDelta::ZERO
    })
}
