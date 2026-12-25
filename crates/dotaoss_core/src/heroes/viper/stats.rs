//! What Viper's effects do to stats.

use super::data::{
    VIPER_CORROSIVE_SKIN_V as CORROSIVE_SKIN, VIPER_NETHERTOXIN_V as NETHERTOXIN,
    VIPER_POISON_ATTACK_V as POISON_ATTACK, VIPER_VIPER_STRIKE_V as VIPER_STRIKE,
};
use super::formulas::viper_strike_slow;
use crate::{EffectStat, Laying, StatDelta, percent_to_bp, stat_points};

/// Poison Attack's slow and cut of magic resistance, and with the Shard of armor, a share a stack.
pub fn poison_attack_slow(laying: &Laying<'_>) -> EffectStat {
    let slow = laying.stacked(laying.value(&POISON_ATTACK.movement_speed).0) / 1000;
    let magic_resist = laying.stacked(laying.int(&POISON_ATTACK.magic_resistance));
    let armor = laying.stacked(laying.int(&POISON_ATTACK.shard_armor_reduction) * 10);
    EffectStat::of(StatDelta {
        move_speed_bp: percent_to_bp(stat_points(-slow)),
        magic_resist_pct: stat_points(-magic_resist),
        armor_tenths: stat_points(-armor),
        ..StatDelta::ZERO
    })
}

/// Nethertoxin's slow of attacks.
pub fn nethertoxin(laying: &Laying<'_>) -> EffectStat {
    EffectStat::of(StatDelta {
        attack_speed: -(laying.int(&NETHERTOXIN.attack_slow) as i16),
        ..StatDelta::ZERO
    })
}

/// Corrosive Skin's slow of the attacks of whoever strikes Viper, from out of his Scepter's reach.
pub fn corrosive_skin_slow(laying: &Laying<'_>) -> EffectStat {
    EffectStat::of(StatDelta {
        attack_speed: -(laying.int(&CORROSIVE_SKIN.bonus_attack_speed) as i16),
        ..StatDelta::ZERO
    })
}

/// Viper Strike's slow of movement and attacks, which fades over its whole time.
pub fn viper_strike(laying: &Laying<'_>) -> EffectStat {
    let (elapsed, lifetime) = laying.age;
    let fading = |value| {
        let left = lifetime.saturating_sub(elapsed);
        viper_strike_slow(laying.int(value), left, lifetime) as i16
    };
    EffectStat::of(StatDelta {
        move_speed_bp: percent_to_bp(-fading(&VIPER_STRIKE.bonus_movement_speed)),
        attack_speed: -fading(&VIPER_STRIKE.bonus_attack_speed),
        ..StatDelta::ZERO
    })
}
