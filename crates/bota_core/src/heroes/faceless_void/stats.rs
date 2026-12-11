//! What Faceless Void's effects do to stats.

use super::data::FACELESS_VOID_TIME_DILATION_V as TIME_DILATION;
use crate::{EffectStat, Laying, StatDelta};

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
        move_speed_pct: fade(move_speed_pct),
        attack_speed: fade(attack_speed),
        ..StatDelta::ZERO
    })
}
