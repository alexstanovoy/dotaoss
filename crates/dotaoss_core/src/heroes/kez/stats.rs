//! What Kez's effects do to stats.

use super::data::{
    KEZ_ECHO_SLASH_V as ECHO_SLASH, KEZ_FALCON_RUSH_V as FALCON_RUSH,
    KEZ_GRAPPLING_CLAW_V as GRAPPLING_CLAW, KEZ_RAVENS_VEIL_V as RAVENS_VEIL,
    KEZ_SHODO_SAI_V as SHODO_SAI, KEZ_SWITCH_WEAPONS_V as SWITCH_WEAPONS,
};
use crate::rules::NOMINAL_BP;
use crate::{EffectStat, Laying, StatDelta, percent_to_bp};

/// A script value as whole points: a value no `i16` holds is the largest one.
fn narrow(value: i32) -> i16 {
    i16::try_from(value).unwrap_or(i16::MAX)
}

/// A script value as whole points: a value no `i16` holds is nothing.
fn narrow_or_nothing(value: i32) -> i16 {
    i16::try_from(value).unwrap_or(0)
}

/// The haste of switching to the Sai.
pub fn sai_swap(laying: &Laying<'_>) -> EffectStat {
    EffectStat::of(StatDelta {
        move_speed_bp: percent_to_bp(narrow(
            laying.int(&SWITCH_WEAPONS.sai_swap_bonus_movement_speed),
        )),
        ..StatDelta::ZERO
    })
}

/// The spell amplification of switching to the Katana. What it adds to his attacks, the
/// discipline does.
pub fn katana_swap(laying: &Laying<'_>) -> EffectStat {
    let bonus = narrow(laying.int(&SWITCH_WEAPONS.katana_swap_bonus_damage));
    EffectStat::of(StatDelta {
        spell_amp_pct: bonus,
        ..StatDelta::ZERO
    })
}

/// Falcon Rush's attack speed and slow resistance.
pub fn falcon_rush(laying: &Laying<'_>) -> EffectStat {
    EffectStat {
        delta: StatDelta {
            attack_speed: narrow_or_nothing(laying.int(&FALCON_RUSH.bonus_attack_speed)),
            ..StatDelta::ZERO
        },
        slow_resist_bp: (laying.int(&FALCON_RUSH.slow_resist) * NOMINAL_BP / 100)
            .clamp(0, NOMINAL_BP),
        ..EffectStat::ZERO
    }
}

/// The slow of holding a parry up.
pub fn shodo_sai_parry(laying: &Laying<'_>) -> EffectStat {
    EffectStat::of(StatDelta {
        move_speed_bp: percent_to_bp(-narrow_or_nothing(laying.int(&SHODO_SAI.speed_penalty))),
        ..StatDelta::ZERO
    })
}

/// Raven's Veil's haste.
pub fn ravens_veil(laying: &Laying<'_>) -> EffectStat {
    EffectStat::of(StatDelta {
        move_speed_bp: percent_to_bp(narrow_or_nothing(laying.int(&RAVENS_VEIL.bonus_ms))),
        ..StatDelta::ZERO
    })
}

/// The slow Echo Slash's strikes leave.
pub fn echo_slash_slow(laying: &Laying<'_>) -> EffectStat {
    EffectStat::of(StatDelta {
        move_speed_bp: percent_to_bp(-narrow_or_nothing(laying.int(&ECHO_SLASH.tag_slow))),
        ..StatDelta::ZERO
    })
}

/// The slow a Grappling Claw lays as its pull lands: the number the pull kept as it was cast,
/// else the script's.
pub fn grappling_claw_slow(laying: &Laying<'_>) -> EffectStat {
    let slow = laying.kept_or(0, &GRAPPLING_CLAW.katana_ms_slow_pct);
    EffectStat::of(StatDelta {
        move_speed_bp: percent_to_bp(-i16::try_from(slow).unwrap_or(0)),
        ..StatDelta::ZERO
    })
}
