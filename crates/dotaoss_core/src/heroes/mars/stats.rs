//! What Mars's effects do to stats.

use super::data::{
    MARS_ARENA_OF_BLOOD_V as ARENA_OF_BLOOD, MARS_BULWARK_V as BULWARK,
    MARS_DAUNTLESS_V as DAUNTLESS, MARS_GODS_REBUKE_V as GODS_REBUKE, MARS_SPEAR_V as SPEAR,
};
use crate::{EffectStat, Laying, StatDelta, percent_to_bp, tenths_to_hundredths};

/// The slow the trail of the Spear's Shard leaves.
pub fn spear_burn(laying: &Laying<'_>) -> EffectStat {
    EffectStat::of(StatDelta {
        move_speed_bp: percent_to_bp(
            -(laying.int(&SPEAR.shard_move_slow_pct).clamp(0, 100) as i16),
        ),
        ..StatDelta::ZERO
    })
}

/// God's Rebuke's slow.
pub fn gods_rebuke_slow(laying: &Laying<'_>) -> EffectStat {
    EffectStat::of(StatDelta {
        move_speed_bp: percent_to_bp(
            -(laying.int(&GODS_REBUKE.knockback_slow).clamp(0, 100) as i16),
        ),
        ..StatDelta::ZERO
    })
}

/// The slow Mars takes on while Bulwark holds.
pub fn bulwark_active(laying: &Laying<'_>) -> EffectStat {
    EffectStat::of(StatDelta {
        move_speed_bp: percent_to_bp(
            -(laying.int(&BULWARK.redirect_speed_penatly).clamp(0, 100) as i16),
        ),
        ..StatDelta::ZERO
    })
}

/// Dauntless's regeneration amplification, a share for every enemy hero besides the one Mars
/// stands against, which the laying holds as its stacks.
pub fn dauntless(laying: &Laying<'_>) -> EffectStat {
    let amplified =
        i64::from(laying.int(&DAUNTLESS.health_regen_per_enemy)) * i64::from(laying.stacks);
    EffectStat::of(StatDelta {
        hp_regen_amp_pct: amplified.clamp(0, i64::from(i16::MAX)) as i16,
        ..StatDelta::ZERO
    })
}

/// The health regeneration the Arena of Blood gives the allies inside it.
pub fn arena_regen(laying: &Laying<'_>) -> EffectStat {
    EffectStat::of(StatDelta {
        hp_regen_hundredths: tenths_to_hundredths(
            (laying.int(&ARENA_OF_BLOOD.health_regen) * 10).clamp(0, i32::from(i16::MAX)) as i16,
        ),
        ..StatDelta::ZERO
    })
}

/// The attack damage a death inside the Scepter's Arena of Blood gives, for every one.
pub fn arena_kill_buff(laying: &Laying<'_>) -> EffectStat {
    EffectStat::of(StatDelta {
        damage_bp: percent_to_bp(
            laying
                .int(&ARENA_OF_BLOOD.arena_kill_buff_damage_pct)
                .clamp(0, 500) as i16,
        ),
        ..StatDelta::ZERO
    })
}
