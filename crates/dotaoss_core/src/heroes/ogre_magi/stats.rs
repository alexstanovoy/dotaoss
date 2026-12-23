//! What Ogre Magi's effects do to stats.

use super::data::{OGRE_MAGI_BLOODLUST_V as BLOODLUST, OGRE_MAGI_IGNITE_V as IGNITE};
use crate::effect_stat::effect_forms;
use crate::{EffectStat, Laying, StatDelta, percent_to_bp};

effect_forms! {
    /// Bloodlust on an ally of the Ogre Magi's, or on the Ogre Magi himself, whose attack speed
    /// bonus is his own.
    BloodlustForm {
        Ally,
        Own,
    }
}

/// Bloodlust's haste and attack speed.
pub fn bloodlust(laying: &Laying<'_>) -> EffectStat {
    let attack_speed = match laying.form::<BloodlustForm>() {
        BloodlustForm::Ally => &BLOODLUST.bonus_attack_speed,
        BloodlustForm::Own => &BLOODLUST.self_bonus,
    };
    EffectStat::of(StatDelta {
        move_speed_bp: percent_to_bp(laying.int(&BLOODLUST.bonus_movement_speed) as i16),
        attack_speed: laying.int(attack_speed) as i16,
        ..StatDelta::ZERO
    })
}

/// The slow the burn of Ignite lays.
pub fn ignite(laying: &Laying<'_>) -> EffectStat {
    EffectStat::of(StatDelta {
        move_speed_bp: percent_to_bp(laying.int(&IGNITE.slow_movement_speed_pct) as i16),
        ..StatDelta::ZERO
    })
}
