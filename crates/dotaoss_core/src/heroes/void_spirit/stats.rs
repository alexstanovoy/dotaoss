//! What Void Spirit's effects do to stats.

use super::data::{
    VOID_SPIRIT_ASTRAL_STEP_V as ASTRAL_STEP, VOID_SPIRIT_INTRINSIC_EDGE_V as INTRINSIC_EDGE,
};
use crate::{EffectStat, Laying, StatDelta, percent_to_bp};

/// The slow Astral Step leaves until its mark goes off.
pub fn astral_step_debuff(laying: &Laying<'_>) -> EffectStat {
    EffectStat::of(StatDelta {
        move_speed_bp: percent_to_bp(-(laying.int(&ASTRAL_STEP.movement_slow_pct) as i16)),
        ..StatDelta::ZERO
    })
}

/// What Intrinsic Edge makes of attributes, in percent: of what they give besides damage, and of
/// the damage.
pub fn intrinsic_edge() -> (i32, i32) {
    (
        100 + INTRINSIC_EDGE.secondary_stat_bonus_pct.first().int(),
        100 + INTRINSIC_EDGE.damage_stat_bonus_pct.first().int(),
    )
}
