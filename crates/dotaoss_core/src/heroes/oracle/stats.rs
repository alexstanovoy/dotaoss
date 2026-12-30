//! What Oracle's effects do to stats.

use super::data::{
    ORACLE_DIVINERS_DECK_V as DIVINERS_DECK, ORACLE_FALSE_PROMISE_V as FALSE_PROMISE,
    ORACLE_FATES_EDICT_V as FATES_EDICT, ORACLE_RAIN_OF_DESTINY_V as RAIN_OF_DESTINY,
};
use crate::effect_stat::effect_forms;
use crate::{EffectStat, Laying, StatDelta};

effect_forms! {
    /// Rain of Destiny on an ally of Oracle's, whose healing it amplifies, or on an enemy, whose
    /// healing it cuts.
    RainOfDestinyForm {
        Ally,
        Enemy,
    }
}

/// The magic resistance Fate's Edict gives, to an ally or an enemy alike.
pub fn fates_edict(laying: &Laying<'_>) -> EffectStat {
    EffectStat::of(StatDelta {
        magic_resist_pct: laying.int(&FATES_EDICT.magic_damage_resistance_pct_tooltip) as i16,
        ..StatDelta::ZERO
    })
}

/// The healing Rain of Destiny amplifies for allies and cuts for enemies.
pub fn rain_of_destiny(laying: &Laying<'_>) -> EffectStat {
    let amplified = laying.int(&RAIN_OF_DESTINY.heal_amp) as i16;
    EffectStat::of(StatDelta {
        heal_amp_pct: match laying.form::<RainOfDestinyForm>() {
            RainOfDestinyForm::Ally => amplified,
            RainOfDestinyForm::Enemy => -amplified,
        },
        ..StatDelta::ZERO
    })
}

/// The armor False Promise gives.
pub fn false_promise(laying: &Laying<'_>) -> EffectStat {
    EffectStat::of(StatDelta {
        armor_tenths: (laying.int(&FALSE_PROMISE.bonus_armor) * 10) as i16,
        ..StatDelta::ZERO
    })
}

/// The spell amplification the Death card gives.
pub fn deck_death(laying: &Laying<'_>) -> EffectStat {
    EffectStat::of(StatDelta {
        spell_amp_pct: laying.int(&DIVINERS_DECK.spell_amplification) as i16,
        ..StatDelta::ZERO
    })
}

/// The bonus intelligence the World card gives as a percentage of the wearer's intelligence.
pub fn deck_the_world(laying: &Laying<'_>) -> EffectStat {
    let pct = i64::from(laying.int(&DIVINERS_DECK.int_bonus_pct));
    let int_raw = i64::from(laying.wearer_attributes.0.intelligence.raw);
    let bonus_tenths = (int_raw * pct * 10) / (100 * (1i64 << dotaoss_proto::Fixed::FRAC_BITS));
    EffectStat::of(StatDelta {
        int_tenths: crate::stat_points(
            bonus_tenths.clamp(i64::from(i32::MIN), i64::from(i32::MAX)) as i32,
        ),
        ..StatDelta::ZERO
    })
}

/// The healing the Lovers card amplifies.
pub fn deck_the_lovers(laying: &Laying<'_>) -> EffectStat {
    EffectStat::of(StatDelta {
        outgoing_heal_amp_pct: laying.int(&DIVINERS_DECK.heal_amplification) as i16,
        ..StatDelta::ZERO
    })
}
