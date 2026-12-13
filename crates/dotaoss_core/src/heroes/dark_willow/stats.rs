//! What Dark Willow's effects do to stats.

use super::data::DARK_WILLOW_SHADOW_REALM_V as SHADOW_REALM;
use crate::{EffectStat, Laying, StatDelta};

/// Shadow Realm's attack range.
pub fn shadow_realm_buff(laying: &Laying<'_>) -> EffectStat {
    EffectStat::of(StatDelta {
        attack_range: laying.int(&SHADOW_REALM.attack_range_bonus) as i16,
        ..StatDelta::ZERO
    })
}
