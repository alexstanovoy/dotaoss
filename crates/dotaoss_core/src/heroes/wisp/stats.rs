//! What Io's effects do to stats.

use super::data::{
    WISP_OVERCHARGE_V as OVERCHARGE, WISP_SPIRITS_V as SPIRITS, WISP_TETHER_V as TETHER,
};
use crate::{EffectStat, Laying, StatDelta, percent_to_bp};

/// The speed Tether gives the ally it holds.
pub fn tether_haste(laying: &Laying<'_>) -> EffectStat {
    EffectStat::of(StatDelta {
        move_speed_bp: percent_to_bp(laying.int(&TETHER.movespeed) as i16),
        ..StatDelta::ZERO
    })
}

/// The slow of movement and attacks the beam of a Tether lays on the enemies it crosses.
pub fn tether_slow(laying: &Laying<'_>) -> EffectStat {
    let slow = laying.int(&TETHER.slow) as i16;
    EffectStat::of(StatDelta {
        move_speed_bp: percent_to_bp(-slow),
        attack_speed: -slow,
        ..StatDelta::ZERO
    })
}

/// The slow the Scepter's exploding Spirits lay.
pub fn spirits_slow(laying: &Laying<'_>) -> EffectStat {
    EffectStat::of(StatDelta {
        move_speed_bp: percent_to_bp(-(laying.int(&SPIRITS.scepter_slow_pct) as i16)),
        ..StatDelta::ZERO
    })
}

/// The attack speed and spell amplification Overcharge gives.
pub fn overcharge(laying: &Laying<'_>) -> EffectStat {
    EffectStat::of(StatDelta {
        attack_speed: laying.int(&OVERCHARGE.bonus_attack_speed) as i16,
        spell_amp_pct: laying.int(&OVERCHARGE.bonus_spell_amp) as i16,
        ..StatDelta::ZERO
    })
}
