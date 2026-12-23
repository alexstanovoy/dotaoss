//! What Timbersaw's effects do to stats.

use dotaoss_proto::{Attribute, Fixed};

use super::data::{
    SHREDDER_CHAKRAM_V as CHAKRAM, SHREDDER_FLAMETHROWER_V as FLAMETHROWER,
    SHREDDER_REACTIVE_ARMOR_V as REACTIVE_ARMOR, SHREDDER_WHIRLING_DEATH_V as WHIRLING_DEATH,
};
use crate::{EffectStat, Laying, StatDelta, percent_to_bp};

/// The tenths of an attribute `points` whole points lose to `pct` percent. What is lost keeps its
/// fraction, and what is left of the attribute is what is rounded (measured on build 7029).
fn lost_tenths(points: Fixed, pct: i32) -> i16 {
    -((points.to_int() * pct / 10).clamp(0, i32::from(i16::MAX)) as i16)
}

/// What Whirling Death takes from its wearer: a share of its primary attribute, or a smaller
/// share of each of the three where it has none.
pub fn whirling_death_debuff(laying: &Laying<'_>) -> EffectStat {
    let (attributes, primary) = laying.wearer_attributes;
    let share = laying.int(&WHIRLING_DEATH.stat_loss_pct);
    let universal = laying.int(&WHIRLING_DEATH.stat_loss_univ);
    EffectStat::of(match primary {
        Some(Attribute::Strength) => StatDelta {
            str_tenths: lost_tenths(attributes.strength, share),
            ..StatDelta::ZERO
        },
        Some(Attribute::Agility) => StatDelta {
            agi_tenths: lost_tenths(attributes.agility, share),
            ..StatDelta::ZERO
        },
        Some(Attribute::Intelligence) => StatDelta {
            int_tenths: lost_tenths(attributes.intelligence, share),
            ..StatDelta::ZERO
        },
        None => StatDelta {
            str_tenths: lost_tenths(attributes.strength, universal),
            agi_tenths: lost_tenths(attributes.agility, universal),
            int_tenths: lost_tenths(attributes.intelligence, universal),
            ..StatDelta::ZERO
        },
    })
}

/// The armor and health regeneration of each Reactive Armor stack (the laying's stacks).
pub fn reactive_armor_stack(laying: &Laying<'_>) -> EffectStat {
    let armor_milli = laying.value(&REACTIVE_ARMOR.bonus_armor).0;
    let regen_milli = laying.value(&REACTIVE_ARMOR.bonus_hp_regen).0;
    EffectStat::of(
        StatDelta {
            armor_tenths: ((armor_milli + 50) / 100) as i16,
            hp_regen_hundredths: regen_milli / 10,
            ..StatDelta::ZERO
        }
        .scaled(laying.stacks),
    )
}

/// The slow of the flames a Flamethrower leaves.
pub fn flamethrower_damage(laying: &Laying<'_>) -> EffectStat {
    EffectStat::of(StatDelta {
        move_speed_bp: percent_to_bp(-(laying.int(&FLAMETHROWER.move_slow_pct) as i16)),
        ..StatDelta::ZERO
    })
}

/// The slow of a Chakram's pass, one step of it and another for every few percent of health its
/// wearer has lost (the laying's stacks; measured on build 7029); the step and the slow it gives are the numbers the Chakram kept
/// (the slow, then the health step).
pub fn chakram_debuff(laying: &Laying<'_>) -> EffectStat {
    let slow_per_step = laying.kept_or(0, &CHAKRAM.slow);
    let health_step = laying.kept_or(1, &CHAKRAM.slow_health_percentage).max(1);
    let steps = 1 + i32::from(laying.stacks) / health_step;
    EffectStat::of(StatDelta {
        move_speed_bp: percent_to_bp(-((steps * slow_per_step).clamp(0, 100) as i16)),
        ..StatDelta::ZERO
    })
}
