//! What Shadow Fiend's effects do to stats.

use super::data::NEVERMORE_REQUIEM_V as REQUIEM;
use super::numbers::REQUIEM_MAGIC_BREAK_PCT;
use crate::{EffectStat, Laying, StatDelta, percent_to_bp};

/// What a line of Requiem lays on whoever it burns: the slow of its speed, and the magic
/// resistance it tears, none since 7.42. The world gives the tear it laid as the first number
/// the effect kept.
pub fn requiem_slow(laying: &Laying<'_>) -> EffectStat {
    let tear = laying
        .kept(0)
        .unwrap_or(REQUIEM_MAGIC_BREAK_PCT[laying.rank.min(REQUIEM_MAGIC_BREAK_PCT.len() - 1)]);
    EffectStat::of(StatDelta {
        move_speed_bp: percent_to_bp(laying.int(&REQUIEM.requiem_reduction_ms) as i16),
        magic_resist_pct: -(tear as i16),
        ..StatDelta::ZERO
    })
}
