//! What Slardar's effects do to stats.

use super::data::{
    SLARDAR_AMPLIFY_DAMAGE_V as CORROSIVE_HAZE, SLARDAR_SEABORN_SENTINEL_V as SEABORN_SENTINEL,
    SLARDAR_SLITHEREEN_CRUSH_V as SLITHEREEN_CRUSH, SLARDAR_SPRINT_V as GUARDIAN_SPRINT,
};
use dotaoss_proto::Fixed;

use crate::{EffectStat, Laying, StatDelta, percent_to_bp, rules};

/// The speed Guardian Sprint gives, and the slow resistance it holds, which falls to nothing
/// over the time that follows its burst.
pub fn guardian_sprint(laying: &Laying<'_>) -> EffectStat {
    let burst = GUARDIAN_SPRINT
        .speed_burst_max_duration
        .first()
        .secs()
        .ticks();
    let fading = laying.age.1.saturating_sub(burst);
    EffectStat {
        delta: StatDelta {
            move_speed_bp: percent_to_bp(
                laying
                    .int(&GUARDIAN_SPRINT.bonus_speed)
                    .clamp(0, i32::from(i16::MAX)) as i16,
            ),
            ..StatDelta::ZERO
        },
        slow_resist_bp: laying
            .fade_out(Fixed::from_int(rules::NOMINAL_BP), fading)
            .to_int(),
        ..EffectStat::ZERO
    }
}

/// The slow of movement and attacks a Slithereen Crush lingers with.
pub fn slithereen_crush_slow(laying: &Laying<'_>) -> EffectStat {
    EffectStat::of(StatDelta {
        move_speed_bp: percent_to_bp(
            laying
                .int(&SLITHEREEN_CRUSH.crush_extra_slow)
                .clamp(-100, 0) as i16,
        ),
        attack_speed: laying
            .int(&SLITHEREEN_CRUSH.crush_attack_slow_tooltip)
            .clamp(-500, 0) as i16,
        ..StatDelta::ZERO
    })
}

/// The armor Corrosive Haze takes.
pub fn corrosive_haze(laying: &Laying<'_>) -> EffectStat {
    let armor = laying.int(&CORROSIVE_HAZE.armor_reduction);
    EffectStat::of(StatDelta {
        armor_tenths: (armor * 10).clamp(i32::from(i16::MIN), i32::from(i16::MAX)) as i16,
        ..StatDelta::ZERO
    })
}

/// What the river gives Slardar in its water: speed, armor, status resistance and damage, and
/// the health regeneration that is the extra of the modifier.
pub fn seaborn_sentinel_river(laying: &Laying<'_>) -> EffectStat {
    let at_most = |value: i32| value.clamp(0, i32::from(i16::MAX)) as i16;
    EffectStat {
        delta: StatDelta {
            move_speed_bp: percent_to_bp(at_most(laying.int(&SEABORN_SENTINEL.river_speed))),
            armor_tenths: at_most(laying.value(&SEABORN_SENTINEL.puddle_armor).0 / 100),
            status_resist_pct: laying
                .int(&SEABORN_SENTINEL.puddle_status_resistance)
                .clamp(0, 100) as i16,
            damage_pct: at_most(laying.value(&SEABORN_SENTINEL.river_damage_pct).0 / 1000),
            ..StatDelta::ZERO
        },
        hp_regen: laying.fixed(&SEABORN_SENTINEL.puddle_regen),
        ..EffectStat::ZERO
    }
}
