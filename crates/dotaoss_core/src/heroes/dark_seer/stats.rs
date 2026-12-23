//! What Dark Seer's effects do to stats.

use super::data::{DARK_SEER_SURGE_V as SURGE, DARK_SEER_WALL_OF_REPLICA_V as WALL_OF_REPLICA};
use crate::{EffectStat, Laying, StatDelta, percent_to_bp};

/// The slow of Surge's trail.
pub fn surge_trail(laying: &Laying<'_>) -> EffectStat {
    EffectStat::of(StatDelta {
        move_speed_bp: percent_to_bp(
            -(laying.int(&SURGE.trail_move_slow).abs().clamp(0, 100) as i16),
        ),
        ..StatDelta::ZERO
    })
}

/// Wall of Replica's slow.
pub fn wall_slow(laying: &Laying<'_>) -> EffectStat {
    EffectStat::of(StatDelta {
        move_speed_bp: percent_to_bp(
            -(laying.int(&WALL_OF_REPLICA.movement_slow).clamp(0, 100) as i16),
        ),
        ..StatDelta::ZERO
    })
}
