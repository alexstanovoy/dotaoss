//! What Faceless Void's effects do to stats.

use super::data::{
    FACELESS_VOID_CHRONOSPHERE_V as CHRONOSPHERE, FACELESS_VOID_TIME_DILATION_V as TIME_DILATION,
};
use crate::{EffectStat, Laying, StatDelta, percent_to_bp};

/// The Shard's Time Dilation haste on Faceless Void: move and attack speed for each cooldown it
/// froze (the laying's stacks), fading to nothing over its lifetime. It keeps its move and
/// attack speed at their most.
pub fn time_dilation_selfbuff(laying: &Laying<'_>) -> EffectStat {
    let stacks = i32::from(laying.stacks);
    let most = |at, value| {
        laying
            .kept(at)
            .unwrap_or_else(|| (laying.int(value) * stacks).min(i32::from(i16::MAX))) as i16
    };
    let move_speed_pct = most(0, &TIME_DILATION.self_movespeed_tooltip);
    let attack_speed = most(1, &TIME_DILATION.self_attackspeed_tooltip);
    let (elapsed, lifetime) = laying.age;
    let fade = |value: i16| {
        if lifetime == 0 {
            return value;
        }
        let left = lifetime.saturating_sub(elapsed) as i32;
        (i32::from(value) * left / lifetime as i32) as i16
    };
    EffectStat::of(StatDelta {
        move_speed_bp: percent_to_bp(fade(move_speed_pct)),
        attack_speed: fade(attack_speed),
        ..StatDelta::ZERO
    })
}

/// The speed Chronosphere sets for the units of its caster's side inside it: Dota's
/// `MOVESPEED_ABSOLUTE`, so Faceless Void runs at exactly 1000 whatever else hastes or slows him
/// ([`crate::move_speed::effect_move_rule`]).
pub const CHRONOSPHERE_MOVE_SPEED: i32 = 1000;

/// The attack speed Chronosphere's talent adds for Faceless Void and what he owns. Its speed is
/// no flat bonus but a rule ([`CHRONOSPHERE_MOVE_SPEED`]).
pub fn chronosphere_selfbuff(laying: &Laying<'_>) -> EffectStat {
    EffectStat::of(StatDelta {
        attack_speed: laying.int(&CHRONOSPHERE.bonus_attack_speed) as i16,
        ..StatDelta::ZERO
    })
}

/// The slow of movement and attacks, and the damage, Time Dilation lays on one enemy: the numbers
/// per cooldown its cast kept (move and attack speed, in that order), else the script's, for
/// each ability of the enemy on cooldown, and one (the stacks).
pub fn time_dilation_slow(laying: &Laying<'_>) -> EffectStat {
    let stacks = i32::from(laying.stacks);
    let per = |at, value| laying.kept(at).unwrap_or_else(|| laying.int(value).max(0));
    EffectStat::of(StatDelta {
        move_speed_bp: percent_to_bp(-((per(0, &TIME_DILATION.slow) * stacks) as i16)),
        attack_speed: -((per(1, &TIME_DILATION.attack_slow) * stacks) as i16),
        ..StatDelta::ZERO
    })
}
