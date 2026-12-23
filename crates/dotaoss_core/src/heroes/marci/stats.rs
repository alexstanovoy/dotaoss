//! What Marci's effects do to stats.

use super::data::{
    MARCI_BODYGUARD_V as BODYGUARD, MARCI_COMPANION_RUN_V as COMPANION_RUN,
    MARCI_GRAPPLE_V as GRAPPLE, MARCI_UNLEASH_V as UNLEASH,
};
use crate::{EffectStat, Laying, StatDelta, percent_to_bp};

/// Dispose's slow.
pub fn dispose_slow(laying: &Laying<'_>) -> EffectStat {
    EffectStat::of(StatDelta {
        move_speed_bp: percent_to_bp(-(laying.int(&GRAPPLE.movement_slow_pct).abs() as i16)),
        ..StatDelta::ZERO
    })
}

/// The haste Rebound gives its ally, and Marci with her Shard.
pub fn rebound_speed(laying: &Laying<'_>) -> EffectStat {
    EffectStat::of(StatDelta {
        move_speed_bp: percent_to_bp(laying.int(&COMPANION_RUN.ally_movespeed_pct) as i16),
        ..StatDelta::ZERO
    })
}

/// The damage Bodyguard lends its ally: the share of Marci's bonus damage the ally takes.
pub fn bodyguarded(laying: &Laying<'_>) -> EffectStat {
    let bonus_damage = laying.int(&BODYGUARD.bonus_damage);
    let share_pct = laying.int(&BODYGUARD.max_partner_penalty);
    EffectStat::of(StatDelta {
        damage_pct: (bonus_damage * share_pct / 100) as i16,
        ..StatDelta::ZERO
    })
}

/// Unleash's haste for Marci.
pub fn unleash(laying: &Laying<'_>) -> EffectStat {
    EffectStat::of(StatDelta {
        move_speed_bp: percent_to_bp(laying.int(&UNLEASH.bonus_movespeed) as i16),
        ..StatDelta::ZERO
    })
}

/// The attack speed Unleash's flurry gives Marci.
pub fn unleash_flurry(laying: &Laying<'_>) -> EffectStat {
    EffectStat::of(StatDelta {
        attack_speed: laying.int(&UNLEASH.flurry_bonus_attack_speed) as i16,
        ..StatDelta::ZERO
    })
}

/// The slow of movement and attack speed Unleash's strikes and pulses leave.
pub fn unleash_pulse_debuff(laying: &Laying<'_>) -> EffectStat {
    EffectStat::of(StatDelta {
        move_speed_bp: percent_to_bp(-(laying.int(&UNLEASH.pulse_move_slow_pct).abs() as i16)),
        attack_speed: -(laying.int(&UNLEASH.pulse_attack_slow_pct).abs() as i16),
        ..StatDelta::ZERO
    })
}
