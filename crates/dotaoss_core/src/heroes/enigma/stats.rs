//! What Enigma's effects do to stats.

use super::EIDOLON_UNITS;
use super::data::{
    ENIGMA_DEMONIC_CONVERSION_V as DEMONIC_CONVERSION, ENIGMA_EVENT_HORIZON_V as EVENT_HORIZON,
};
use crate::{EffectStat, Laying, StatDelta, percent_to_bp};

/// An Eidolon's speed, attack speed and reach above what its unit definition holds at the rank
/// of Demonic Conversion that made it.
pub fn eidolon(laying: &Laying<'_>) -> EffectStat {
    let unit = &EIDOLON_UNITS[laying.rank.min(EIDOLON_UNITS.len() - 1)];
    let above = |value: &crate::Lv, base: i32| {
        (laying.int(value) - base).clamp(i32::from(i16::MIN), i32::from(i16::MAX)) as i16
    };
    EffectStat::of(StatDelta {
        move_speed: above(&DEMONIC_CONVERSION.eidelon_base_movespeed, unit.move_speed),
        attack_speed: laying
            .int(&DEMONIC_CONVERSION.eidolon_bonus_attack_speed)
            .clamp(0, i32::from(i16::MAX)) as i16,
        attack_range: above(&DEMONIC_CONVERSION.eidolon_attack_range, unit.attack_range),
        ..StatDelta::ZERO
    })
}

/// Event Horizon's slow of enemies facing the bearer.
pub fn event_horizon(laying: &Laying<'_>) -> EffectStat {
    EffectStat::of(StatDelta {
        move_speed_bp: percent_to_bp(
            -(laying.int(&EVENT_HORIZON.speed_bonus).clamp(0, 100) as i16),
        ),
        ..StatDelta::ZERO
    })
}
