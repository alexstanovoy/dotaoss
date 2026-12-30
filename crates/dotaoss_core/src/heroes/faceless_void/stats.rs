//! What Faceless Void's effects do to stats.

use super::data::{
    FACELESS_VOID_CHRONOSPHERE_V as CHRONOSPHERE, FACELESS_VOID_TIME_DILATION_V as TIME_DILATION,
};
use crate::effect_stat::share;
use crate::{EffectStat, Laying, StatDelta, percent_to_bp, stat_points};

/// Whole stacks remaining on a Time Dilation Shard self-buff as it fades linearly over its
/// lifetime: `ceil(stacks * left / lifetime)`, so the final stack stays until expiry.
pub fn time_dilation_selfbuff_stacks(stacks: u16, elapsed: u32, lifetime: u32) -> u16 {
    if lifetime == 0 {
        return stacks;
    }
    let left = lifetime.saturating_sub(elapsed);
    if left == 0 || stacks == 0 {
        return 0;
    }
    let num = u64::from(stacks) * u64::from(left) + u64::from(lifetime) - 1;
    (num / u64::from(lifetime)).min(u64::from(u16::MAX)) as u16
}

/// The Shard's Time Dilation haste on Faceless Void: move and attack speed for each cooldown it
/// froze (the laying's stacks), losing whole stacks linearly over its lifetime.
pub fn time_dilation_selfbuff(laying: &Laying<'_>) -> EffectStat {
    let (elapsed, lifetime) = laying.age;
    let whole_stacks = if laying.kept(0).is_some() && laying.stacks == 0 {
        None
    } else {
        Some(time_dilation_selfbuff_stacks(
            laying.stacks,
            elapsed,
            lifetime,
        ))
    };
    let scaled = |at, value| {
        if let Some(stacks) = whole_stacks {
            let per = laying.kept(at).unwrap_or_else(|| laying.int(value));
            stat_points(per.saturating_mul(i32::from(stacks)))
        } else {
            let full = laying.kept(at).unwrap_or(0);
            match lifetime {
                0 => stat_points(full),
                _ => stat_points(share(full, lifetime.saturating_sub(elapsed), lifetime)),
            }
        }
    };
    EffectStat::of(StatDelta {
        move_speed_bp: percent_to_bp(scaled(0, &TIME_DILATION.self_movespeed_tooltip)),
        attack_speed: scaled(1, &TIME_DILATION.self_attackspeed_tooltip),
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
    let slow = |at, value| {
        let each = laying.kept(at).unwrap_or_else(|| laying.int(value).max(0));
        stat_points(-laying.stacked(each))
    };
    EffectStat::of(StatDelta {
        move_speed_bp: percent_to_bp(slow(0, &TIME_DILATION.slow)),
        attack_speed: slow(1, &TIME_DILATION.attack_slow),
        ..StatDelta::ZERO
    })
}
