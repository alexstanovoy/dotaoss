//! What Bounty Hunter's effects do to stats.

use super::data::{
    BOUNTY_HUNTER_SHURIKEN_TOSS_V as SHURIKEN_TOSS, BOUNTY_HUNTER_TRACK_V as TRACK,
    BOUNTY_HUNTER_WIND_WALK_V as WIND_WALK,
};
use crate::{EffectStat, Laying, StatDelta, percent_to_bp};

/// Shadow Walk's haste and cut of incoming damage once its wearer has faded.
pub fn wind_walk(laying: &Laying<'_>) -> EffectStat {
    EffectStat::of(StatDelta {
        move_speed_bp: percent_to_bp(
            laying.int(&WIND_WALK.bonus_move_speed_pct).clamp(0, 200) as i16
        ),
        incoming_damage_bp: percent_to_bp(
            -(laying.int(&WIND_WALK.damage_reduction_pct).clamp(0, 100) as i16),
        ),
        ..StatDelta::ZERO
    })
}

/// Shuriken Toss's slow.
pub fn wind_walk_slow(laying: &Laying<'_>) -> EffectStat {
    EffectStat::of(StatDelta {
        move_speed_bp: percent_to_bp(-(laying.int(&SHURIKEN_TOSS.slow).clamp(0, 100) as i16)),
        ..StatDelta::ZERO
    })
}

/// Track's incoming damage amplification.
pub fn track(laying: &Laying<'_>) -> EffectStat {
    EffectStat::of(StatDelta {
        incoming_damage_bp: percent_to_bp(laying.int(&TRACK.target_damage_amp).clamp(0, 200) as i16),
        ..StatDelta::ZERO
    })
}
