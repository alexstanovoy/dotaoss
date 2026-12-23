//! What Ursa's effects do to stats.

use super::data::{
    URSA_EARTHSHOCK_V as EARTHSHOCK, URSA_ENRAGE_V as ENRAGE, URSA_OVERPOWER_V as OVERPOWER,
};
use crate::{EffectStat, Laying, StatDelta, percent_to_bp};

/// Earthshock's slow.
pub fn earthshock_slow(laying: &Laying<'_>) -> EffectStat {
    EffectStat::of(StatDelta {
        move_speed_bp: percent_to_bp(laying.int(&EARTHSHOCK.movement_slow) as i16),
        ..StatDelta::ZERO
    })
}

/// Overpower's attack speed and slow resistance, whole while any of its attacks is left.
pub fn overpower(laying: &Laying<'_>) -> EffectStat {
    if laying.stacks == 0 {
        return EffectStat::ZERO;
    }
    EffectStat {
        delta: StatDelta {
            attack_speed: laying.int(&OVERPOWER.attack_speed_bonus_pct) as i16,
            ..StatDelta::ZERO
        },
        slow_resist_bp: laying.int(&OVERPOWER.slow_resist) * 100,
        ..EffectStat::ZERO
    }
}

/// Enrage's cut of incoming damage and its status resistance.
pub fn enrage(laying: &Laying<'_>) -> EffectStat {
    EffectStat::of(StatDelta {
        incoming_damage_bp: percent_to_bp(-(laying.int(&ENRAGE.damage_reduction) as i16)),
        status_resist_pct: laying.int(&ENRAGE.status_resistance) as i16,
        ..StatDelta::ZERO
    })
}
