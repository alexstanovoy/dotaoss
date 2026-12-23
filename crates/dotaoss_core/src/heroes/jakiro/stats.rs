//! What Jakiro's effects do to stats.

use super::data::{
    JAKIRO_DUAL_BREATH_V as DUAL_BREATH, JAKIRO_LIQUID_FIRE_V as LIQUID_FIRE,
    JAKIRO_LIQUID_ICE_V as LIQUID_ICE, JAKIRO_MACROPYRE_V as MACROPYRE,
};
use crate::{EffectStat, Laying, StatDelta, percent_to_bp};

/// Dual Breath's ice, which slows move and attack speed: the script gives the slows as the
/// numbers they are, negative.
pub fn dual_breath_slow(laying: &Laying<'_>) -> EffectStat {
    EffectStat::of(StatDelta {
        move_speed_bp: percent_to_bp(laying.int(&DUAL_BREATH.slow_movement_speed_pct) as i16),
        attack_speed: laying.int(&DUAL_BREATH.slow_attack_speed_pct) as i16,
        ..StatDelta::ZERO
    })
}

/// The slow at the ice edges of Macropyre.
pub fn macropyre_ice_slow(laying: &Laying<'_>) -> EffectStat {
    EffectStat::of(StatDelta {
        move_speed_bp: percent_to_bp(-(laying.int(&MACROPYRE.ice_edge_movement_slow) as i16)),
        ..StatDelta::ZERO
    })
}

/// The slow of attacks the burn of Liquid Fire lays.
pub fn liquid_fire_burn(laying: &Laying<'_>) -> EffectStat {
    EffectStat::of(StatDelta {
        attack_speed: laying.int(&LIQUID_FIRE.slow_attack_speed_pct) as i16,
        ..StatDelta::ZERO
    })
}

/// The slow Liquid Ice lays.
pub fn liquid_ice_debuff(laying: &Laying<'_>) -> EffectStat {
    EffectStat::of(StatDelta {
        move_speed_bp: percent_to_bp(-(laying.int(&LIQUID_ICE.movement_slow) as i16)),
        ..StatDelta::ZERO
    })
}
