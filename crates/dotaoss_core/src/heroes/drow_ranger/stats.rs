//! What Drow Ranger's effects do to stats.

use super::data::{
    DROW_RANGER_FROST_ARROWS_V as FROST_ARROWS, DROW_RANGER_GLACIER_V as GLACIER,
    DROW_RANGER_TRUESHOT_V as PRECISION_AURA, DROW_RANGER_WAVE_OF_SILENCE_V as GUST,
};
use crate::effect_stat::effect_forms;
use dotaoss_proto::Fixed;

use crate::{EffectStat, Laying, StatDelta, percent_to_bp};

effect_forms! {
    /// Precision Aura on Drow Ranger herself, or on an ally in its reach, who gets a share of
    /// what she gives herself.
    PrecisionAuraForm {
        Owner,
        Ally,
    }
}

/// Frost Arrows' slow.
pub fn frost_arrows_slow(laying: &Laying<'_>) -> EffectStat {
    EffectStat::of(StatDelta {
        move_speed_bp: percent_to_bp(
            laying
                .int(&FROST_ARROWS.frost_arrows_movement_speed)
                .clamp(-100, 0) as i16,
        ),
        ..StatDelta::ZERO
    })
}

/// The cut of healing and regeneration one Hypothermia stack brings.
pub fn frost_arrows_hypothermia(laying: &Laying<'_>) -> EffectStat {
    let cut = laying
        .int(&FROST_ARROWS.shard_regen_reduction_pct_per_stack)
        .clamp(0, 100) as i16;
    EffectStat::of(
        StatDelta {
            heal_amp_pct: -cut,
            ..StatDelta::ZERO
        }
        .scaled(laying.stacks),
    )
}

/// The slow Hypothermia's burst leaves.
pub fn frost_arrows_hypothermia_slow(laying: &Laying<'_>) -> EffectStat {
    EffectStat::of(StatDelta {
        move_speed_bp: percent_to_bp(
            -(laying
                .int(&FROST_ARROWS.shard_burst_move_slow_pct)
                .clamp(0, 100) as i16),
        ),
        ..StatDelta::ZERO
    })
}

/// The haste Gust gives Drow Ranger.
pub fn gust_self_buff(laying: &Laying<'_>) -> EffectStat {
    EffectStat::of(StatDelta {
        move_speed_bp: percent_to_bp(laying.int(&GUST.bonus_movespeed).clamp(0, 200) as i16),
        ..StatDelta::ZERO
    })
}

/// The reach the Glacier's hilltop gives. The damage it gives is no stat: Marksmanship adds it
/// to the blows it lands from high ground.
pub fn glacier_hilltop(laying: &Laying<'_>) -> EffectStat {
    EffectStat::of(StatDelta {
        attack_range: laying
            .int(&GLACIER.attack_range_bonus)
            .clamp(0, i32::from(i16::MAX)) as i16,
        ..StatDelta::ZERO
    })
}

/// Precision Aura's agility: a share of the caster's agility, and for an ally a share of that,
/// in whole points for a reader that keeps whole attributes. Drow herself takes hers in full
/// precision from [`precision_aura_share`].
pub fn precision_aura_buff(laying: &Laying<'_>) -> EffectStat {
    let own = (i64::from(laying.caster_agility)
        * i64::from(laying.int(&PRECISION_AURA.trueshot_agi_bonus))
        / 100)
        .clamp(0, i64::from(i16::MAX)) as i16;
    let points = match laying.form::<PrecisionAuraForm>() {
        PrecisionAuraForm::Owner => own,
        PrecisionAuraForm::Ally => {
            (i32::from(own) * laying.int(&PRECISION_AURA.trueshot_agi_bonus_allies_pct) / 100)
                .clamp(0, i32::from(i16::MAX)) as i16
        }
    };
    EffectStat::of(StatDelta {
        agi_tenths: points.saturating_mul(10),
        ..StatDelta::ZERO
    })
}

/// The agility Precision Aura gives an ally of Drow's: its `trueshot_agi_bonus_allies_pct` percent of
/// what it gives herself, kept to the last fixed-point bit as well.
pub fn precision_aura_ally_share(laying: &Laying<'_>, agility: Fixed) -> Fixed {
    let pct = laying.int(&PRECISION_AURA.trueshot_agi_bonus_allies_pct);
    precision_aura_share(laying, agility).mul_ratio(pct.max(0), 100)
}

/// The agility Precision Aura gives Drow herself: its `trueshot_agi_bonus` percent of the
/// `agility` she has without it, kept to the last fixed-point bit. Dota 7.42a: 11% of 24 is 2.64,
/// so she has 26.64 agility (`GetAgility`) and 4.44 armor from it, not 26 and 4.333.
pub fn precision_aura_share(laying: &Laying<'_>, agility: Fixed) -> Fixed {
    let pct = i64::from(laying.int(&PRECISION_AURA.trueshot_agi_bonus).max(0));
    let raw = i64::from(agility.raw.max(0)) * pct / 100;
    Fixed {
        raw: raw.min(i64::from(i32::MAX)) as i32,
    }
}
