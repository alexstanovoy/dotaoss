//! What Dawnbreaker's effects do to stats.

use super::data::{
    DAWNBREAKER_BREAK_OF_DAWN_V as BREAK_OF_DAWN,
    DAWNBREAKER_CELESTIAL_HAMMER_V as CELESTIAL_HAMMER, DAWNBREAKER_FIRE_WREATH_V as STARBREAKER,
};
use crate::effect_stat::effect_forms;
use crate::{EffectStat, Laying, StatDelta, percent_to_bp};

effect_forms! {
    /// The Shard's Starbreaker on Dawnbreaker: its slow, or below the swing's floor of move
    /// speed a flat cut in its stead, which the laying holds as its stacks.
    StarbreakerForm {
        Slowed,
        Floored,
    }
}

effect_forms! {
    /// Celestial Hammer's flare on an enemy, or on an ally the Scepter's hammer hastens.
    CelestialHammerForm {
        Enemy,
        Ally,
    }
}

/// The Shard's Starbreaker on Dawnbreaker: magic resistance and a slow, or the flat cut in its
/// floored form.
pub fn starbreaker_caster(laying: &Laying<'_>) -> EffectStat {
    let magic_resist_pct = laying.int(&STARBREAKER.immunity_resist).clamp(0, 100) as i16;
    if laying.form::<StarbreakerForm>() == StarbreakerForm::Floored {
        return EffectStat::of(StatDelta {
            magic_resist_pct,
            move_speed: -(laying.stacks.min(i16::MAX as u16) as i16),
            ..StatDelta::ZERO
        });
    }
    EffectStat::of(StatDelta {
        magic_resist_pct,
        move_speed_bp: percent_to_bp(
            -(laying
                .int(&STARBREAKER.shard_movement_penalty)
                .clamp(0, 100) as i16),
        ),
        ..StatDelta::ZERO
    })
}

/// Starbreaker's swipe slow.
pub fn starbreaker_slow(laying: &Laying<'_>) -> EffectStat {
    EffectStat::of(StatDelta {
        move_speed_bp: percent_to_bp(
            -(laying.int(&STARBREAKER.swipe_slow).abs().clamp(0, 100) as i16),
        ),
        ..StatDelta::ZERO
    })
}

/// Celestial Hammer's flare: a slow on enemies, and with the Scepter the same haste on allies.
pub fn celestial_hammer_burn(laying: &Laying<'_>) -> EffectStat {
    let slow = laying.int(&CELESTIAL_HAMMER.move_slow).clamp(0, 100) as i16;
    EffectStat::of(StatDelta {
        move_speed_bp: percent_to_bp(match laying.form::<CelestialHammerForm>() {
            CelestialHammerForm::Enemy => -slow,
            CelestialHammerForm::Ally => slow,
        }),
        ..StatDelta::ZERO
    })
}

/// Break of Dawn's damage, from its most at dawn to nothing at dusk: the laying's age is how
/// far the half-day has gone, of its length. The Scepter turns it into amplification of the same
/// size for the healing she gives as well.
pub fn break_of_dawn(laying: &Laying<'_>) -> EffectStat {
    let most = i64::from(laying.int(&BREAK_OF_DAWN.max_dmg_pct).clamp(0, 500));
    let (elapsed, length) = laying.age;
    let length = i64::from(length).max(1);
    let left = length - i64::from(elapsed).min(length);
    let damage_pct = ((most * left + length - 1) / length) as i16;
    let heal_amp_pct = if laying.int(&BREAK_OF_DAWN.heal_amp) > 0 {
        damage_pct
    } else {
        0
    };
    EffectStat::of(StatDelta {
        damage_bp: percent_to_bp(damage_pct),
        outgoing_heal_amp_pct: heal_amp_pct,
        ..StatDelta::ZERO
    })
}
