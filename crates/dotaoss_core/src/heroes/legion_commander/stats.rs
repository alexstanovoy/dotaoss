//! What Legion Commander's effects do to stats.

use super::data::{
    LEGION_COMMANDER_OUTFIGHT_THEM_V as OUTFIGHT_THEM,
    LEGION_COMMANDER_OVERWHELMING_ODDS_V as OVERWHELMING_ODDS,
    LEGION_COMMANDER_PRESS_THE_ATTACK_V as PRESS_THE_ATTACK,
};
use crate::{EffectStat, Laying, StatDelta, percent_to_bp, tenths_to_hundredths};

/// Overwhelming Odds's attack speed on Legion Commander.
pub fn overwhelming_odds(laying: &Laying<'_>) -> EffectStat {
    EffectStat::of(StatDelta {
        attack_speed: laying.int(&OVERWHELMING_ODDS.bonus_attack_speed) as i16,
        ..StatDelta::ZERO
    })
}

/// Overwhelming Odds's slow.
pub fn overwhelming_odds_slow(laying: &Laying<'_>) -> EffectStat {
    EffectStat::of(StatDelta {
        move_speed_bp: percent_to_bp(-(laying.int(&OVERWHELMING_ODDS.movement_slow) as i16)),
        ..StatDelta::ZERO
    })
}

/// Press the Attack's haste and health regeneration.
pub fn press_the_attack(laying: &Laying<'_>) -> EffectStat {
    let regen = laying.int(&PRESS_THE_ATTACK.hp_regen) * 10;
    EffectStat::of(StatDelta {
        move_speed_bp: percent_to_bp(laying.int(&PRESS_THE_ATTACK.move_speed) as i16),
        hp_regen_hundredths: tenths_to_hundredths(
            regen.clamp(i32::from(i16::MIN), i32::from(i16::MAX)) as i16,
        ),
        ..StatDelta::ZERO
    })
}

/// Press the Attack's magic resistance while it makes its target debuff immune.
pub fn press_the_attack_immunity(laying: &Laying<'_>) -> EffectStat {
    EffectStat::of(StatDelta {
        magic_resist_pct: laying.int(&PRESS_THE_ATTACK.immunity_resist) as i16,
        ..StatDelta::ZERO
    })
}

/// Outfight Them!'s armor on the attacker, from the bearer of the innate: whole on the bearer,
/// its ally factor on anyone else.
pub fn outfight_them_buff(laying: &Laying<'_>) -> EffectStat {
    let tenths = (laying.value(&OUTFIGHT_THEM.armor).0 / 100).clamp(0, i32::from(i16::MAX));
    let armor_tenths = if laying.on_caster {
        tenths
    } else {
        (tenths * laying.int(&OUTFIGHT_THEM.ally_factor) / 100).clamp(0, i32::from(i16::MAX))
    };
    EffectStat::of(StatDelta {
        armor_tenths: armor_tenths as i16,
        ..StatDelta::ZERO
    })
}
