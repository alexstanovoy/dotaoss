//! What Winter Wyvern's effects do to stats.

use super::data::{
    WINTER_WYVERN_ARCTIC_BURN_V as ARCTIC_BURN, WINTER_WYVERN_COLD_EMBRACE_V as COLD_EMBRACE,
    WINTER_WYVERN_SPLINTER_BLAST_V as SPLINTER_BLAST,
    WINTER_WYVERN_WINTERS_CURSE_V as WINTERS_CURSE,
};
use crate::effect_stat::effect_forms;
use crate::{EffectStat, Laying, StatDelta, percent_to_bp};

effect_forms! {
    /// Arctic Burn's flight, with Aghanim's Scepter (which adds speed) or without.
    ArcticBurnForm {
        Plain,
        Scepter,
    }
}

impl ArcticBurnForm {
    /// The form of a flight by a caster who holds the Scepter or not.
    pub fn of_scepter(scepter: bool) -> Self {
        if scepter { Self::Scepter } else { Self::Plain }
    }
}

/// The attack range, and with the Scepter the speed, Arctic Burn's flight gives.
pub fn arctic_burn_flight(laying: &Laying<'_>) -> EffectStat {
    let scepter = laying.form::<ArcticBurnForm>() == ArcticBurnForm::Scepter;
    EffectStat::of(StatDelta {
        attack_range: laying.int(&ARCTIC_BURN.attack_range_bonus) as i16,
        move_speed_bp: percent_to_bp(if scepter {
            laying.int(&ARCTIC_BURN.movement_scepter) as i16
        } else {
            0
        }),
        ..StatDelta::ZERO
    })
}

/// The slow Arctic Burn lays with the damage of its burn.
pub fn arctic_burn_slow(laying: &Laying<'_>) -> EffectStat {
    EffectStat::of(StatDelta {
        move_speed_bp: percent_to_bp(-(laying.int(&ARCTIC_BURN.move_slow) as i16)),
        ..StatDelta::ZERO
    })
}

/// The slow a Splinter Blast lays.
pub fn splinter_blast_slow(laying: &Laying<'_>) -> EffectStat {
    EffectStat::of(StatDelta {
        move_speed_bp: percent_to_bp(laying.int(&SPLINTER_BLAST.bonus_movespeed) as i16),
        ..StatDelta::ZERO
    })
}

/// The damage Cold Embrace's Shard gives once the embrace ends.
pub fn cold_embrace_damage_buff(laying: &Laying<'_>) -> EffectStat {
    EffectStat::of(StatDelta {
        damage_bp: percent_to_bp(laying.int(&COLD_EMBRACE.damage_buff_pct) as i16),
        ..StatDelta::ZERO
    })
}

/// The attack speed an ally takes while it is taunted into attacking the cursed.
pub fn winters_curse_taunt(laying: &Laying<'_>) -> EffectStat {
    EffectStat::of(StatDelta {
        attack_speed: laying.int(&WINTERS_CURSE.bonus_attack_speed) as i16,
        ..StatDelta::ZERO
    })
}

/// The intelligence an Eldwurm's Edda gave, whole points of its wearer's base intelligence the
/// effect kept as it was consumed.
pub fn eldwurms_edda(laying: &Laying<'_>) -> EffectStat {
    let points = laying.kept(0).unwrap_or(0) as i16;
    EffectStat::of(StatDelta {
        int_tenths: points.saturating_mul(10),
        ..StatDelta::ZERO
    })
}
