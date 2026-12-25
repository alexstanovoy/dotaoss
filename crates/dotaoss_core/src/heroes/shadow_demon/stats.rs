//! What Shadow Demon's effects do to stats.

use super::data::{SHADOW_DEMON_DEMONIC_PURGE_V as DEMONIC_PURGE, SHADOW_DEMON_MENACE_V as MENACE};
use crate::effect_stat::share;
use crate::{EffectStat, Laying, StatDelta, percent_to_bp, stat_points};

/// The slow of Demonic Purge, which eases from its most to its least over the purge. It takes
/// the two numbers the purge kept (its most, then its least) and the age of the purge; at no age
/// it is the most.
pub fn purge_slow(laying: &Laying<'_>) -> EffectStat {
    let most = laying.kept_or(0, &DEMONIC_PURGE.max_slow);
    let least = laying.kept_or(1, &DEMONIC_PURGE.min_slow);
    let (elapsed, lifetime) = laying.age;
    let slow = match lifetime {
        0 => most,
        _ => least + share(most - least, lifetime.saturating_sub(elapsed), lifetime),
    };
    EffectStat::of(StatDelta {
        move_speed_bp: percent_to_bp(stat_points(-slow)),
        ..StatDelta::ZERO
    })
}

/// The damage every stack of Menace makes its wearer take besides.
pub fn menace(laying: &Laying<'_>) -> EffectStat {
    let per_stack = laying.value(&MENACE.stack).0 / 10;
    EffectStat::of(StatDelta {
        incoming_damage_bp: laying.stacked(per_stack),
        ..StatDelta::ZERO
    })
}
