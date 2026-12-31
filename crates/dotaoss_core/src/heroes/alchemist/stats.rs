//! What Alchemist's effects do to stats.

use super::data::{
    ALCHEMIST_ACID_SPRAY_V as ACID_SPRAY, ALCHEMIST_BERSERK_POTION_V as BERSERK_POTION,
    ALCHEMIST_CHEMICAL_RAGE_V as CHEMICAL_RAGE,
    ALCHEMIST_CORROSIVE_WEAPONRY_V as CORROSIVE_WEAPONRY,
    ALCHEMIST_GOBLINS_GREED_V as GOBLINS_GREED,
    ALCHEMIST_UNSTABLE_CONCOCTION_V as UNSTABLE_CONCOCTION,
};
use crate::{EffectStat, Laying, StatDelta, percent_to_bp, tenths_to_hundredths};

/// Acid Spray's cut of its victims' armor.
pub fn acid_spray(laying: &Laying<'_>) -> EffectStat {
    EffectStat::of(StatDelta {
        armor_tenths: -(laying.int(&ACID_SPRAY.armor_reduction) as i16 * 10),
        ..StatDelta::ZERO
    })
}

/// Unstable Concoction's haste while Alchemist brews it.
pub fn unstable_concoction_brew(laying: &Laying<'_>) -> EffectStat {
    EffectStat::of(StatDelta {
        move_speed_bp: percent_to_bp(laying.int(&UNSTABLE_CONCOCTION.move_speed) as i16),
        ..StatDelta::ZERO
    })
}

/// Berserk Potion's attack speed, move speed and health regeneration.
pub fn berserk_potion(laying: &Laying<'_>) -> EffectStat {
    EffectStat::of(StatDelta {
        attack_speed: laying.int(&BERSERK_POTION.attack_speed) as i16,
        move_speed: laying.int(&BERSERK_POTION.move_speed) as i16,
        hp_regen_hundredths: tenths_to_hundredths(
            (laying.int(&BERSERK_POTION.hp_regen) * 10) as i16,
        ),
        ..StatDelta::ZERO
    })
}

/// Chemical Rage's health regeneration and move speed.
pub fn chemical_rage(laying: &Laying<'_>) -> EffectStat {
    EffectStat::of(StatDelta {
        hp_regen_hundredths: tenths_to_hundredths(
            (laying.int(&CHEMICAL_RAGE.bonus_health_regen) * 10) as i16,
        ),
        move_speed: laying.int(&CHEMICAL_RAGE.bonus_movespeed) as i16,
        ..StatDelta::ZERO
    })
}

/// Greevil's Greed's bonus damage, a stack for each gold the next kill brings.
pub fn goblins_greed(laying: &Laying<'_>) -> EffectStat {
    EffectStat::of(
        StatDelta {
            damage: laying.int(&GOBLINS_GREED.damage) as i16,
            ..StatDelta::ZERO
        }
        .scaled(laying.stacks),
    )
}

/// Corrosive Weaponry's stacking slow and base attack damage cut.
pub fn corrosive_weaponry(laying: &Laying<'_>) -> EffectStat {
    let slow_milli = i64::from(laying.value(&CORROSIVE_WEAPONRY.slow_per_stack).0);
    let dmg_milli = i64::from(laying.value(&CORROSIVE_WEAPONRY.attack_dmg_per_stack).0);
    let stacks = i64::from(laying.stacks);
    EffectStat::of(StatDelta {
        move_speed_bp: -((slow_milli * stacks / 10).clamp(0, 10_000) as i32),
        damage_bp: -((dmg_milli * stacks / 10).clamp(0, 10_000) as i32),
        ..StatDelta::ZERO
    })
}

/// Aghanim's Scepter Synth bonus attack damage per gifted Scepter stack.
pub fn scepter_bonus_damage(laying: &Laying<'_>) -> EffectStat {
    EffectStat::of(
        StatDelta {
            damage: laying.int(&GOBLINS_GREED.scepter_bonus_damage) as i16,
            ..StatDelta::ZERO
        }
        .scaled(laying.stacks),
    )
}
