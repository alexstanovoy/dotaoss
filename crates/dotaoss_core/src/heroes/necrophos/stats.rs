//! What Necrophos's effects do to stats.

use super::data::{
    NECROLYTE_GHOST_SHROUD_V as GHOST_SHROUD, NECROLYTE_HEARTSTOPPER_AURA_V as HEARTSTOPPER_AURA,
    NECROLYTE_REAPERS_SCYTHE_V as REAPERS_SCYTHE,
};
use super::formulas::sadist_regen_milli;
use crate::{Buff, EffectStat, Laying, Stat, StatDelta, stat_points};

/// Ghost Shroud on Necrophos: extra incoming magic damage (-20% MR) and amplified restoration.
pub fn ghost_shroud(laying: &Laying<'_>) -> EffectStat {
    EffectStat::of(StatDelta {
        magic_resist_pct: stat_points(laying.int(&GHOST_SHROUD.bonus_damage)),
        heal_amp_pct: stat_points(laying.int(&GHOST_SHROUD.heal_bonus)),
        ..StatDelta::ZERO
    })
}

/// The slow of the enemies around a Ghost Shroud, which the shroud keeps as it is cast.
pub fn ghost_shroud_aura_buff(laying: &Laying<'_>) -> Buff {
    Buff::flat(&[(
        Stat::MovePct,
        -laying.kept_or(0, &GHOST_SHROUD.movement_speed),
    )])
}

/// [`ghost_shroud_aura_buff`] as a recording re-derives it.
pub fn ghost_shroud_aura(laying: &Laying<'_>) -> EffectStat {
    EffectStat::of_buff(&ghost_shroud_aura_buff(laying))
}

/// Heartstopper Aura decay (% of max health per second) and L20 talent restoration reduction.
pub fn heartstopper_aura(laying: &Laying<'_>) -> EffectStat {
    let decay_bp = laying.value(&HEARTSTOPPER_AURA.aura_damage).0 / 10;
    let cut_bp = laying
        .int(&HEARTSTOPPER_AURA.heal_reduction_pct)
        .saturating_mul(100);
    EffectStat {
        delta: StatDelta {
            hp_regen_pct: -stat_points(decay_bp),
            ..StatDelta::ZERO
        },
        restoration_cut_bp: cut_bp,
        ..EffectStat::ZERO
    }
}

/// Sadist kill stacks: health and mana regeneration per second scaled by caster level and stacks.
pub fn sadist_counter(laying: &Laying<'_>) -> EffectStat {
    let level = laying.caster_level.clamp(1, 255) as u8;
    let per_stack_milli = i64::from(sadist_regen_milli(level));
    let total_hundredths = (per_stack_milli * i64::from(laying.stacks)) / 10;
    EffectStat::of(StatDelta {
        hp_regen_hundredths: total_hundredths.clamp(0, i64::from(i32::MAX)) as i32,
        mana_regen_hundredths: stat_points(total_hundredths.clamp(0, i64::from(i32::MAX)) as i32),
        ..StatDelta::ZERO
    })
}

/// Reaper's Scythe permanent kill counter: health and mana regeneration from kills.
/// When `kept[0]` holds the exact accumulated regen across mixed ranks, uses it directly;
/// otherwise multiplies kill stacks by the current rank's per-kill values.
pub fn reapers_scythe_kill_counter(laying: &Laying<'_>) -> EffectStat {
    let (hp_per_sec, mp_per_sec) = match laying.kept(0) {
        Some(total) => (i64::from(total.max(0)), i64::from(total.max(0))),
        None => {
            let stacks = i64::from(laying.stacks);
            (
                i64::from(laying.int(&REAPERS_SCYTHE.hp_per_kill)).saturating_mul(stacks),
                i64::from(laying.int(&REAPERS_SCYTHE.mana_per_kill)).saturating_mul(stacks),
            )
        }
    };
    let hp_hundredths = hp_per_sec.saturating_mul(100);
    let mp_hundredths = mp_per_sec.saturating_mul(100);
    EffectStat::of(StatDelta {
        hp_regen_hundredths: hp_hundredths.clamp(i64::from(i32::MIN), i64::from(i32::MAX)) as i32,
        mana_regen_hundredths: stat_points(
            mp_hundredths.clamp(i64::from(i32::MIN), i64::from(i32::MAX)) as i32,
        ),
        ..StatDelta::ZERO
    })
}
