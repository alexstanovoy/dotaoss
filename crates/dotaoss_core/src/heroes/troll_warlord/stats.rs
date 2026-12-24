//! What Troll Warlord's effects do to stats.

use super::data::{
    TROLL_WARLORD_BATTLE_TRANCE_V as BATTLE_TRANCE,
    TROLL_WARLORD_BERSERKERS_RAGE_V as BERSERKERS_RAGE, TROLL_WARLORD_FERVOR_V as FERVOR,
    TROLL_WARLORD_WHIRLING_AXES_MELEE_V as AXES_MELEE,
    TROLL_WARLORD_WHIRLING_AXES_RANGED_V as AXES_RANGED,
};
use crate::{EffectStat, Laying, StatDelta, percent_to_bp};

/// The slow of movement and attacks a maiming blow of Berserker's Rage lays.
pub fn berserkers_rage_maim(laying: &Laying<'_>) -> EffectStat {
    EffectStat::of(StatDelta {
        move_speed_bp: percent_to_bp(
            -(laying.int(&BERSERKERS_RAGE.maim_slow).clamp(0, 100) as i16),
        ),
        attack_speed: -(laying.int(&BERSERKERS_RAGE.maim_attack_slow).clamp(0, 200) as i16),
        ..StatDelta::ZERO
    })
}

/// The slow a ranged Whirling Axe lays.
pub fn whirling_axes_slow(laying: &Laying<'_>) -> EffectStat {
    EffectStat::of(StatDelta {
        move_speed_bp: percent_to_bp(-(laying.int(&AXES_RANGED.movement_speed) as i16)),
        ..StatDelta::ZERO
    })
}

/// The evasion a melee Whirling Axes blinds with.
pub fn whirling_axes_blind(laying: &Laying<'_>) -> EffectStat {
    EffectStat::of(StatDelta {
        evasion_pct: -(laying.int(&AXES_MELEE.blind_pct) as i16),
        ..StatDelta::ZERO
    })
}

/// The attack speed Fervor gives, a share a stack.
pub fn fervor(laying: &Laying<'_>) -> EffectStat {
    EffectStat::of(
        StatDelta {
            attack_speed: laying.int(&FERVOR.attack_speed) as i16,
            ..StatDelta::ZERO
        }
        .scaled(laying.stacks),
    )
}

/// The attack speed, speed and status resistance Battle Trance gives.
pub fn battle_trance(laying: &Laying<'_>) -> EffectStat {
    EffectStat::of(StatDelta {
        attack_speed: laying.int(&BATTLE_TRANCE.attack_speed) as i16,
        move_speed_bp: percent_to_bp(laying.int(&BATTLE_TRANCE.movement_speed) as i16),
        status_resist_pct: laying.int(&BATTLE_TRANCE.status_resistance) as i16,
        ..StatDelta::ZERO
    })
}

/// The share of Battle Trance's attack speed its allies take.
pub fn battle_trance_ally(laying: &Laying<'_>) -> EffectStat {
    let attack_speed = i32::from(laying.int(&BATTLE_TRANCE.attack_speed) as i16);
    let share_pct = laying.int(&BATTLE_TRANCE.attack_speed_share_percent);
    EffectStat::of(StatDelta {
        attack_speed: ((attack_speed * share_pct) / 100) as i16,
        ..StatDelta::ZERO
    })
}
