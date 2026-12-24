//! What Crystal Maiden's effects do to stats.

use super::data::{
    CRYSTAL_MAIDEN_CRYSTAL_NOVA_V as CRYSTAL_NOVA,
    CRYSTAL_MAIDEN_FREEZING_FIELD_V as FREEZING_FIELD,
};
use crate::{Buff, EffectStat, Laying, Stat, StatDelta, percent_to_bp};

/// How slow Crystal Maiden walks through her own Freezing Field, which only her Scepter lets her.
pub fn freezing_field(laying: &Laying<'_>) -> EffectStat {
    EffectStat::of(StatDelta {
        move_speed_bp: percent_to_bp(
            laying.int(&FREEZING_FIELD.shard_self_movement_speed_slow_pct) as i16,
        ),
        ..StatDelta::ZERO
    })
}

/// Crystal Nova's slow of movement and attacks.
pub fn crystal_nova_buff(laying: &Laying<'_>) -> Buff {
    Buff::flat(&[
        (Stat::MovePct, laying.int(&CRYSTAL_NOVA.movespeed_slow)),
        (
            Stat::AttackSpeed,
            laying.int(&CRYSTAL_NOVA.attackspeed_slow),
        ),
    ])
}

/// [`crystal_nova_buff`] as a recording re-derives it.
pub fn crystal_nova(laying: &Laying<'_>) -> EffectStat {
    EffectStat::of_buff(&crystal_nova_buff(laying))
}

/// Freezing Field's slow of movement and attacks.
pub fn freezing_field_slow_buff(laying: &Laying<'_>) -> Buff {
    Buff::flat(&[
        (Stat::MovePct, laying.int(&FREEZING_FIELD.movespeed_slow)),
        (Stat::AttackSpeed, laying.int(&FREEZING_FIELD.attack_slow)),
    ])
}

/// [`freezing_field_slow_buff`] as a recording re-derives it.
pub fn freezing_field_slow(laying: &Laying<'_>) -> EffectStat {
    EffectStat::of_buff(&freezing_field_slow_buff(laying))
}
