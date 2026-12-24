//! What Visage's effects do to stats.

use super::VISAGE_CLOAK_STONE_FORM_V as CLOAK_STONE_FORM;
use super::data::{
    VISAGE_GRAVE_CHILL_V as GRAVE_CHILL, VISAGE_GRAVEKEEPERS_CLOAK_V as GRAVEKEEPERS_CLOAK,
    VISAGE_SILENT_AS_THE_GRAVE_V as SILENT_AS_THE_GRAVE,
    VISAGE_SUMMON_FAMILIARS_STONE_FORM_V as FAMILIAR_STONE_FORM,
    VISAGE_SUMMON_FAMILIARS_V as SUMMON_FAMILIARS,
};
use crate::{EffectStat, Laying, Lv, StatDelta, percent_to_bp, tenths_to_hundredths};

/// The slow of movement and attacks Grave Chill lays.
pub fn grave_chill_debuff(laying: &Laying<'_>) -> EffectStat {
    EffectStat::of(StatDelta {
        move_speed_bp: percent_to_bp(-(laying.int(&GRAVE_CHILL.movespeed_bonus) as i16)),
        attack_speed: -(laying.int(&GRAVE_CHILL.attackspeed_bonus) as i16),
        ..StatDelta::ZERO
    })
}

/// The speed and attack speed Grave Chill gives Visage and his familiars.
pub fn grave_chill_buff(laying: &Laying<'_>) -> EffectStat {
    EffectStat::of(StatDelta {
        move_speed_bp: percent_to_bp(laying.int(&GRAVE_CHILL.movespeed_bonus) as i16),
        attack_speed: laying.int(&GRAVE_CHILL.attackspeed_bonus) as i16,
        ..StatDelta::ZERO
    })
}

/// The speed and damage Silent as the Grave gives.
pub fn silent_as_the_grave(laying: &Laying<'_>) -> EffectStat {
    EffectStat::of(StatDelta {
        move_speed_bp: percent_to_bp(laying.int(&SILENT_AS_THE_GRAVE.movespeed_bonus) as i16),
        damage_bp: percent_to_bp(laying.int(&SILENT_AS_THE_GRAVE.bonus_damage) as i16),
        ..StatDelta::ZERO
    })
}

/// The damage of Silent as the Grave, which stays a while after its flight ends.
pub fn silent_as_the_grave_bonus(laying: &Laying<'_>) -> EffectStat {
    EffectStat::of(StatDelta {
        damage_bp: percent_to_bp(laying.int(&SILENT_AS_THE_GRAVE.bonus_damage) as i16),
        ..StatDelta::ZERO
    })
}

/// The armor one hit of a familiar takes, per stack.
pub fn armor_reduction(laying: &Laying<'_>) -> EffectStat {
    let red = laying.int(&SUMMON_FAMILIARS.armor_reduction_per_hit);
    EffectStat::of(
        StatDelta {
            armor_tenths: -(red * 10) as i16,
            ..StatDelta::ZERO
        }
        .scaled(laying.stacks),
    )
}

/// The damage Gravekeeper's Cloak takes off, from the layers it holds (the stacks) up to its
/// most; its familiars within its radius take the same.
pub fn gravekeepers_cloak(laying: &Laying<'_>) -> EffectStat {
    let per_layer = laying.int(&GRAVEKEEPERS_CLOAK.damage_reduction);
    let most = laying
        .int(&GRAVEKEEPERS_CLOAK.max_damage_reduction)
        .clamp(0, 99);
    let reduction = (i32::from(laying.stacks) * per_layer).min(most);
    EffectStat::of(StatDelta {
        incoming_damage_bp: percent_to_bp(-(reduction as i16)),
        ..StatDelta::ZERO
    })
}

/// The health regeneration, in tenths, of a Stone Form: the number it kept as it was laid (the
/// Shard's self-cast gives a share of its wearer's health over the form), else the script's.
fn stone_form_regen(laying: &Laying<'_>, hp_regen: &Lv) -> EffectStat {
    let tenths = laying
        .kept(0)
        .unwrap_or_else(|| (laying.int(hp_regen) * 10).clamp(0, i32::from(i16::MAX)));
    EffectStat::of(StatDelta {
        hp_regen_hundredths: tenths_to_hundredths(tenths as i16),
        ..StatDelta::ZERO
    })
}

/// The regeneration of Visage's own Stone Form.
pub fn cloak_stone_form(laying: &Laying<'_>) -> EffectStat {
    stone_form_regen(laying, &CLOAK_STONE_FORM.hp_regen)
}

/// The regeneration of a familiar's Stone Form.
pub fn familiar_stone_form(laying: &Laying<'_>) -> EffectStat {
    stone_form_regen(laying, &FAMILIAR_STONE_FORM.hp_regen)
}
