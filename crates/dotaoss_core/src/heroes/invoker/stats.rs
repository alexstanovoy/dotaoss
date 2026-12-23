//! What Invoker's effects do to stats.
//!
//! An orb's attribute reads its numbers at the rank of its orb; an invoked spell's effect reads
//! each number at the level of the orb the number's `levelkey` names ([`crate::LevelKey`]), which
//! a laying's values pick for themselves, whatever rank it holds.

use super::data::{
    FORGED_SPIRIT_MELTING_STRIKE_V as MELTING_STRIKE, INVOKER_ALACRITY_V as ALACRITY,
    INVOKER_EXORT_V as EXORT, INVOKER_GHOST_WALK_V as GHOST_WALK, INVOKER_ICE_WALL_V as ICE_WALL,
    INVOKER_QUAS_V as QUAS, INVOKER_WEX_V as WEX,
};
use dotaoss_proto::Fixed;

use crate::{EffectStat, Laying, StatDelta, percent_to_bp, tenths_to_hundredths};

/// A number held in a stat change, or the most it can hold.
fn narrow(value: i32) -> i16 {
    i16::try_from(value).unwrap_or(i16::MAX)
}

/// What the active Quas orbs (the stacks) and Quas's level (one more than the rank) give:
/// health regeneration for each, Strength for each level.
pub fn quas_instance(laying: &Laying<'_>) -> EffectStat {
    let count = i32::from(laying.stacks);
    let levels = laying.rank as i32 + 1;
    EffectStat::of(StatDelta {
        hp_regen_hundredths: tenths_to_hundredths(narrow(
            count * laying.value(&QUAS.hp_regen_per_instance).0 / 100,
        )),
        str_tenths: narrow((levels * laying.value(&QUAS.strength_bonus).0 / 1000) * 10),
        ..StatDelta::ZERO
    })
}

/// What the active Wex orbs and Wex's level give: speed and attack speed for each, Agility for
/// each level.
pub fn wex_instance(laying: &Laying<'_>) -> EffectStat {
    let count = i32::from(laying.stacks);
    let levels = laying.rank as i32 + 1;
    EffectStat::of(StatDelta {
        // Thousandths of a percent in, basis points out: 0.6% steps stay whole.
        move_speed_bp: count * laying.value(&WEX.move_speed_per_instance).0 / 10,
        attack_speed: narrow(count * laying.value(&WEX.attack_speed_per_instance).0 / 1000),
        agi_tenths: narrow((levels * laying.value(&WEX.agility_bonus).0 / 1000) * 10),
        ..StatDelta::ZERO
    })
}

/// What the active Exort orbs and Exort's level give: damage for each, Intelligence for each
/// level.
pub fn exort_instance(laying: &Laying<'_>) -> EffectStat {
    let count = i32::from(laying.stacks);
    let levels = laying.rank as i32 + 1;
    EffectStat::of(StatDelta {
        damage: narrow(count * laying.value(&EXORT.bonus_damage_per_instance).0 / 1000),
        int_tenths: narrow((levels * laying.value(&EXORT.intelligence_bonus).0 / 1000) * 10),
        ..StatDelta::ZERO
    })
}

/// The speed, health regeneration and mana regeneration Ghost Walk gives its walker.
pub fn ghost_walk(laying: &Laying<'_>) -> EffectStat {
    EffectStat::of(StatDelta {
        move_speed_bp: percent_to_bp(i16::try_from(laying.int(&GHOST_WALK.self_slow)).unwrap_or(0)),
        hp_regen_hundredths: tenths_to_hundredths(
            i16::try_from(laying.value(&GHOST_WALK.health_regen).0 / 100).unwrap_or(i16::MAX),
        ),
        mana_regen_hundredths: (laying.value(&GHOST_WALK.mana_regen).0 / 10)
            .clamp(i32::from(i16::MIN), i32::from(i16::MAX)) as i16,
        ..StatDelta::ZERO
    })
}

/// The slow Ghost Walk lays on the enemies around its walker.
pub fn ghost_walk_slow(laying: &Laying<'_>) -> EffectStat {
    EffectStat::of(StatDelta {
        move_speed_bp: percent_to_bp(
            i16::try_from(laying.int(&GHOST_WALK.enemy_slow)).unwrap_or(0),
        ),
        ..StatDelta::ZERO
    })
}

/// The slow of an Ice Wall: the number its wall kept as it was raised, else the script's.
pub fn ice_wall_slow(laying: &Laying<'_>) -> EffectStat {
    let slow = laying.kept(0).unwrap_or_else(|| laying.int(&ICE_WALL.slow));
    EffectStat::of(StatDelta {
        move_speed_bp: percent_to_bp(i16::try_from(slow).unwrap_or(i16::MIN)),
        ..StatDelta::ZERO
    })
}

/// The attack speed, damage and attack range Alacrity gives.
pub fn alacrity(laying: &Laying<'_>) -> EffectStat {
    EffectStat::of(StatDelta {
        attack_speed: narrow(laying.int(&ALACRITY.bonus_attack_speed)),
        damage: narrow(laying.int(&ALACRITY.bonus_damage)),
        attack_range: narrow(laying.int(&ALACRITY.bonus_attack_range)),
        ..StatDelta::ZERO
    })
}

/// The armor the strikes of Forged Spirits take: the thousandths each took as the last one landed
/// (what the effect keeps), else the script's. The delta holds one strike's in whole tenths, and
/// the armor what all the stacks take, exact.
pub fn melting_strike(laying: &Laying<'_>) -> EffectStat {
    let each = melting_strike_milli(laying);
    EffectStat {
        delta: StatDelta {
            armor_tenths: i16::try_from(-each / 100).unwrap_or(i16::MIN),
            ..StatDelta::ZERO
        },
        armor: Fixed::from_ratio(-each * i32::from(laying.stacks), 1000),
        ..EffectStat::ZERO
    }
}

/// The armor one strike of a Forged Spirit takes, in thousandths.
pub fn melting_strike_milli(laying: &Laying<'_>) -> i32 {
    laying
        .kept(0)
        .unwrap_or_else(|| laying.value(&MELTING_STRIKE.armor_removed).0)
        .max(1)
}
