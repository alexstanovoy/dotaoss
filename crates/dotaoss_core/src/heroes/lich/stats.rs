//! What Lich's effects do to stats.

use super::data::{
    LICH_CHAIN_FROST_V as CHAIN_FROST, LICH_FROST_NOVA_V as FROST_NOVA,
    LICH_FROST_SHIELD_V as FROST_SHIELD, LICH_ICE_SPIRE_V as ICE_SPIRE,
};
use crate::{EffectStat, Laying, StatDelta, percent_to_bp, tenths_to_hundredths};

/// Frost Blast's slow: the same attack slow on every victim of the burst, as build 6997 gives.
pub fn frost_nova_slow(laying: &Laying<'_>) -> EffectStat {
    EffectStat::of(StatDelta {
        move_speed_bp: percent_to_bp(
            laying.int(&FROST_NOVA.slow_movement_speed).clamp(-100, 100) as i16
        ),
        attack_speed: laying
            .int(&FROST_NOVA.slow_attack_speed_primary)
            .clamp(-1000, 1000) as i16,
        ..StatDelta::ZERO
    })
}

/// Frost Shield's cut of incoming damage and its health regeneration on the shielded unit.
pub fn frost_shield(laying: &Laying<'_>) -> EffectStat {
    EffectStat::of(StatDelta {
        incoming_damage_bp: percent_to_bp(
            -(laying.int(&FROST_SHIELD.damage_reduction).clamp(0, 100) as i16),
        ),
        hp_regen_hundredths: tenths_to_hundredths(
            (laying.int(&FROST_SHIELD.health_regen).clamp(0, 1000) * 10) as i16,
        ),
        ..StatDelta::ZERO
    })
}

/// Frost Shield's pulse slow.
pub fn frost_shield_slow(laying: &Laying<'_>) -> EffectStat {
    EffectStat::of(StatDelta {
        move_speed_bp: percent_to_bp(
            -(laying.int(&FROST_SHIELD.movement_slow).clamp(0, 100) as i16),
        ),
        ..StatDelta::ZERO
    })
}

/// Chain Frost's slow.
pub fn chain_frost_slow(laying: &Laying<'_>) -> EffectStat {
    EffectStat::of(StatDelta {
        move_speed_bp: percent_to_bp(
            laying
                .int(&CHAIN_FROST.slow_movement_speed)
                .clamp(-100, 100) as i16,
        ),
        attack_speed: laying
            .int(&CHAIN_FROST.slow_attack_speed)
            .clamp(-1000, 1000) as i16,
        ..StatDelta::ZERO
    })
}

/// Ice Spire's slow around it.
pub fn ice_spire_debuff(laying: &Laying<'_>) -> EffectStat {
    EffectStat::of(StatDelta {
        move_speed_bp: percent_to_bp(laying.int(&ICE_SPIRE.bonus_movespeed).clamp(-100, 100) as i16),
        ..StatDelta::ZERO
    })
}
