//! What Shadow Fiend's effects do to stats.

use super::data::{
    NEVERMORE_DARK_LORD_V as DARK_LORD, NEVERMORE_REQUIEM_V as REQUIEM,
    NEVERMORE_SHADOWRAZE1_V as SHADOWRAZE,
};
use super::formulas::soul_damage;
use super::numbers::{FEAST_ATTACK_SPEED, FEAST_MOVE_PCT, REQUIEM_MAGIC_BREAK_PCT};
use crate::{EffectStat, Laying, StatDelta, ability_rank_value, percent_to_bp};

/// The attack damage Shadow Fiend's Necromastery souls add at the caster's hero level.
pub fn necromastery(laying: &Laying<'_>) -> EffectStat {
    let damage = soul_damage(u32::from(laying.stacks), laying.caster_level.clamp(1, 1000))
        .clamp(0, i32::from(i16::MAX)) as i16;
    EffectStat::of(StatDelta {
        damage,
        ..StatDelta::ZERO
    })
}

/// The armor and magic resistance cut Presence of the Dark Lord lays on nearby enemies.
pub fn presence(laying: &Laying<'_>) -> EffectStat {
    let armor_tenths = (laying.value(&DARK_LORD.presence_armor_reduction).0 / 100)
        .clamp(i32::from(i16::MIN), i32::from(i16::MAX)) as i16;
    let magic_resist_pct = laying
        .int(&DARK_LORD.presence_magic_resistance_reduction)
        .clamp(i32::from(i16::MIN), i32::from(i16::MAX)) as i16;
    EffectStat::of(StatDelta {
        armor_tenths,
        magic_resist_pct,
        ..StatDelta::ZERO
    })
}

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
