//! What Meepo's effects do to stats.

use dotaoss_proto::Fixed;

use super::data::{
    MEEPO_DIVIDED_WE_STAND_V as DIVIDED_WE_STAND, MEEPO_FLING_RELEASE_V as FLING_RELEASE,
    MEEPO_GEOMANCY_V as GEOMANCY, MEEPO_PETRIFY_V as PETRIFY,
};
use crate::{Carried, EffectStat, Laying, StatDelta, percent_to_bp};

/// The share (in percent, `0..=100`) of divided item stats, mana burn, and proc chance
/// each Meepo body retains at `rank` (counted from zero) of Divided We Stand.
pub fn share_pct(rank: usize) -> i32 {
    let penalties: [i32; 4] = DIVIDED_WE_STAND.dps_penalty_pct.value.ints();
    let penalty_pct = penalties[rank.min(penalties.len() - 1)];
    (100 - penalty_pct).clamp(0, 100)
}

/// Leaves each Meepo his share of what the items he and his clones carry give a fighter, by the
/// rank (counted from zero) of Divided We Stand.
pub fn apportion_items(carried: &mut Carried, rank: usize) {
    let penalties: [i32; 4] = DIVIDED_WE_STAND.dps_penalty_pct.value.ints();
    let penalty_pct = penalties[rank.min(penalties.len() - 1)];
    let share_pct = (100 - penalty_pct).clamp(0, 100);
    let share = |value: Fixed| Fixed {
        raw: (i64::from(value.raw) * i64::from(share_pct) / 100) as i32,
    };
    // Dota 7.42a (build 7029) counts whole points of the penalty: +15 at half penalty is +8.
    carried.damage -= carried.damage * penalty_pct / 100;
    carried.attack_speed = carried.attack_speed * share_pct / 100;
    carried.hp = carried.hp * share_pct / 100;
    carried.mana = carried.mana * share_pct / 100;
    carried.hp_regen = share(carried.hp_regen);
    carried.mana_regen = share(carried.mana_regen);
}

/// Dig's continuous health regeneration: `hp_restore` percent of maximum health over `duration`.
pub fn petrify(laying: &Laying<'_>) -> EffectStat {
    let restore_milli = i64::from(laying.value(&PETRIFY.hp_restore).0);
    let duration_milli = i64::from(laying.value(&PETRIFY.duration).0).max(1);
    // `hp_regen_pct` is in basis points of max health per second (100 = 1%/s):
    // 50% over 4s = 12.5%/s = 1250 bp/s.
    let bp_per_second = (restore_milli * 100 / duration_milli).clamp(0, i64::from(i16::MAX)) as i16;
    EffectStat::of(StatDelta {
        hp_regen_pct: bp_per_second,
        ..StatDelta::ZERO
    })
}

/// The slow of the ground a Fling lands on.
pub fn fling_slow(laying: &Laying<'_>) -> EffectStat {
    EffectStat::of(StatDelta {
        move_speed_bp: percent_to_bp(laying.int(&FLING_RELEASE.movement_slow) as i16),
        ..StatDelta::ZERO
    })
}

/// Geomancy's slow of what a Meepo standing in water strikes.
pub fn geostrike_debuff(laying: &Laying<'_>) -> EffectStat {
    EffectStat::of(StatDelta {
        move_speed_bp: percent_to_bp(-(laying.int(&GEOMANCY.water_move_slow) as i16)),
        ..StatDelta::ZERO
    })
}
