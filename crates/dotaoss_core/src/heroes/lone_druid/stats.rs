//! What Lone Druid's effects do to stats.

use super::LONE_DRUID_SAVAGE_ROAR_BEAR_BONUS_SPEED as BEAR_ROAR_BONUS_SPEED;
use super::data::{
    LONE_DRUID_SAVAGE_ROAR_V as SAVAGE_ROAR, LONE_DRUID_SPIRIT_BEAR_FETCH_V as SPIRIT_BEAR_FETCH,
    LONE_DRUID_SPIRIT_LINK_V as SPIRIT_LINK, LONE_DRUID_TRUE_FORM_V as TRUE_FORM,
};
use crate::effect_stat::effect_forms;
use crate::{EffectStat, Laying, StatDelta, percent_to_bp};

effect_forms! {
    /// Savage Roar on a victim of the druid's own, on a victim of his bear's, or, with his Shard,
    /// on an ally it hastens.
    SavageRoarForm {
        DruidFear,
        BearFear,
        ShardHaste,
    }
}

effect_forms! {
    /// Spirit Link's haste on the druid or on his bear, whose numbers differ.
    SpiritLinkForm {
        Druid,
        Bear,
    }
}

/// Savage Roar's haste: what a feared enemy flees with, or with the Shard what an ally runs and
/// attacks with.
pub fn savage_roar(laying: &Laying<'_>) -> EffectStat {
    EffectStat::of(match laying.form::<SavageRoarForm>() {
        SavageRoarForm::DruidFear => StatDelta {
            move_speed_bp: percent_to_bp(
                i16::try_from(laying.int(&SAVAGE_ROAR.bonus_speed)).unwrap_or(0),
            ),
            ..StatDelta::ZERO
        },
        SavageRoarForm::BearFear => StatDelta {
            move_speed_bp: percent_to_bp(
                i16::try_from(laying.int(&BEAR_ROAR_BONUS_SPEED)).unwrap_or(0),
            ),
            ..StatDelta::ZERO
        },
        SavageRoarForm::ShardHaste => StatDelta {
            move_speed_bp: percent_to_bp(laying.int(&SAVAGE_ROAR.shard_movement_speed_pct) as i16),
            attack_speed: laying.int(&SAVAGE_ROAR.shard_attack_speed) as i16,
            ..StatDelta::ZERO
        },
    })
}

/// Aghanim's Shard Savage Roar ally haste (`modifier_lone_druid_rabid`).
pub fn rabid(laying: &Laying<'_>) -> EffectStat {
    EffectStat::of(StatDelta {
        move_speed_bp: percent_to_bp(laying.int(&SAVAGE_ROAR.shard_movement_speed_pct) as i16),
        attack_speed: laying.int(&SAVAGE_ROAR.shard_attack_speed) as i16,
        ..StatDelta::ZERO
    })
}

/// The flat haste Spirit Link gives while the druid and his bear are linked.
pub fn spirit_link_speed(laying: &Laying<'_>) -> EffectStat {
    let speed = match laying.form::<SpiritLinkForm>() {
        SpiritLinkForm::Druid => &SPIRIT_LINK.bonus_movement_speed_druid,
        SpiritLinkForm::Bear => &SPIRIT_LINK.bonus_movement_speed_bear,
    };
    EffectStat::of(StatDelta {
        move_speed: i16::try_from(laying.int(speed)).unwrap_or(0),
        ..StatDelta::ZERO
    })
}

/// What True Form gives once the druid has changed: armor and damage, and slow resistance.
pub fn true_form(laying: &Laying<'_>) -> EffectStat {
    EffectStat {
        delta: StatDelta {
            armor_tenths: i16::try_from(laying.int(&TRUE_FORM.bonus_armor) * 10).unwrap_or(0),
            damage: i16::try_from(laying.int(&TRUE_FORM.bonus_attack_damage)).unwrap_or(0),
            ..StatDelta::ZERO
        },
        slow_resist_bp: laying.int(&TRUE_FORM.bonus_slow_resistance) * 100,
        ..EffectStat::ZERO
    }
}

/// Move-speed slow applied to the Spirit Bear while dragging a fetched target.
pub fn spirit_bear_fetch_self(laying: &Laying<'_>) -> EffectStat {
    EffectStat::of(StatDelta {
        move_speed_bp: percent_to_bp(-(laying.int(&SPIRIT_BEAR_FETCH.self_slow) as i16)),
        ..StatDelta::ZERO
    })
}
