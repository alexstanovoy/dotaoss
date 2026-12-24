//! What Shadow Fiend's effects do to stats.

use super::data::{NEVERMORE_REQUIEM_V as REQUIEM, NEVERMORE_SHADOWRAZE1_V as SHADOWRAZE};
use super::numbers::{FEAST_ATTACK_SPEED, FEAST_MOVE_PCT, REQUIEM_MAGIC_BREAK_PCT};
use crate::{EffectStat, Laying, StatDelta, ability_rank_value, percent_to_bp};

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

/// The slow his Shard gives Shadowraze, a share a stack.
pub fn shadowraze(laying: &Laying<'_>) -> EffectStat {
    let slow = laying.int(&SHADOWRAZE.movement_speed_debuff) * i32::from(laying.stacks);
    EffectStat::of(StatDelta {
        move_speed_bp: percent_to_bp(-(slow.clamp(0, 100) as i16)),
        ..StatDelta::ZERO
    })
}

/// The haste of movement and attacks a Feast of Souls gives while it runs.
pub fn feasting(laying: &Laying<'_>) -> EffectStat {
    EffectStat::of(StatDelta {
        attack_speed: ability_rank_value(&FEAST_ATTACK_SPEED, laying.rank) as i16,
        move_speed_bp: percent_to_bp(ability_rank_value(&FEAST_MOVE_PCT, laying.rank) as i16),
        ..StatDelta::ZERO
    })
}
