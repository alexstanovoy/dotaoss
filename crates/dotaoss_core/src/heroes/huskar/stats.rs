//! What Huskar's effects do to stats.

use dotaoss_proto::Fixed;

use super::berserkers_blood_scale_bp;
use super::data::{
    HUSKAR_BERSERKERS_BLOOD_V as BERSERKERS_BLOOD, HUSKAR_LIFE_BREAK_V as LIFE_BREAK,
};
use crate::{Dec, EffectStat, Laying, Lv, StatDelta, percent_to_bp, rules};

/// The magic resistance Life Break's leap gives Huskar while it lasts.
pub fn life_break_charge(laying: &Laying<'_>) -> EffectStat {
    EffectStat::of(StatDelta {
        magic_resist_pct: laying.int(&LIFE_BREAK.immunity_resist).clamp(0, 100) as i16,
        ..StatDelta::ZERO
    })
}

/// Life Break's slow of move and attack speed.
pub fn life_break_slow(laying: &Laying<'_>) -> EffectStat {
    EffectStat::of(StatDelta {
        move_speed_bp: percent_to_bp(
            -(laying.int(&LIFE_BREAK.movespeed).abs().clamp(0, 100) as i16),
        ),
        attack_speed: -(laying.int(&LIFE_BREAK.attack_speed).abs().clamp(0, 500) as i16),
        ..StatDelta::ZERO
    })
}

/// What Berserker's Blood gives its owner at the health it is at.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BerserkersBlood {
    /// The share of its most that it gives, in basis points.
    pub share_bp: i64,
    pub attack_speed: Fixed,
    pub magic_resist_bp: i32,
}

/// Berserker's Blood on `health` of `max_health`, its values at the rank learned given by
/// `value`: nothing at full health, and its most from the threshold down.
pub fn berserkers_blood(
    health: Fixed,
    max_health: Fixed,
    value: impl Fn(&Lv) -> Dec,
) -> BerserkersBlood {
    let threshold = value(&BERSERKERS_BLOOD.hp_threshold_max)
        .trunc()
        .clamp(0, 99);
    let missing = (i64::from(max_health.raw) - i64::from(health.raw)).max(0);
    let most_missing = (i64::from(max_health.raw) * i64::from(100 - threshold) / 100).max(1);
    let share_bp = berserkers_blood_scale_bp(missing, most_missing);
    let most = |stat| i64::from(value(stat).trunc());
    let attack_speed = most(&BERSERKERS_BLOOD.maximum_attack_speed) * share_bp;
    let magic_resist = most(&BERSERKERS_BLOOD.maximum_magic_resist) * i64::from(rules::NOMINAL_BP)
        / 100
        * share_bp
        / 10_000;
    BerserkersBlood {
        share_bp,
        attack_speed: Fixed::from_ratio(attack_speed.clamp(0, i64::from(i32::MAX)) as i32, 10_000),
        magic_resist_bp: magic_resist.clamp(0, i64::from(rules::NOMINAL_BP)) as i32,
    }
}
