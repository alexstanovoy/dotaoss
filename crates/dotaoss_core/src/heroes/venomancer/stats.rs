//! What Venomancer's effects do to stats.

use super::data::{
    VENOMANCER_NOXIOUS_PLAGUE_V as NOXIOUS_PLAGUE, VENOMANCER_PLAGUE_WARD_V as PLAGUE_WARD,
    VENOMANCER_POISON_STING_V as POISON_STING, VENOMANCER_VENOMOUS_GALE_V as VENOMOUS_GALE,
};
use dotaoss_proto::Fixed;

use crate::{EffectStat, Laying, StatDelta, percent_to_bp};

/// The slow of a Venomous Gale: the number its wave kept as it was cast, else the script's, which
/// the script gives negative. At an age it is the pace it has faded to, on its way to nothing over
/// the effect's lifetime.
pub fn venomous_gale(laying: &Laying<'_>) -> EffectStat {
    let slow = laying
        .kept_or(0, &VENOMOUS_GALE.movement_slow)
        .clamp(-100, 0);
    if laying.age.1 == 0 {
        return EffectStat::of(StatDelta {
            move_speed_bp: percent_to_bp(slow as i16),
            ..StatDelta::ZERO
        });
    }
    EffectStat {
        pace: laying.fade_out(Fixed::from_int(slow), laying.age.1),
        ..EffectStat::ZERO
    }
}

/// The slow and the magic resistance the plague on the one it first infects takes.
pub fn noxious_plague_primary(laying: &Laying<'_>) -> EffectStat {
    EffectStat::of(StatDelta {
        move_speed_bp: percent_to_bp(
            (-laying.int(&NOXIOUS_PLAGUE.movement_slow).clamp(0, 100)) as i16,
        ),
        magic_resist_pct: (-laying.int(&NOXIOUS_PLAGUE.mres_reduce).clamp(0, 100)) as i16,
        ..StatDelta::ZERO
    })
}

/// The slow and the cut of healing a Poison Sting lays at `potency` percent of its strength.
fn poison_sting_at(laying: &Laying<'_>, potency: i64) -> EffectStat {
    let share = |value: i32| (i64::from(value) * potency / 100).clamp(0, 100) as i16;
    EffectStat::of(StatDelta {
        move_speed_bp: percent_to_bp(-share(laying.int(&POISON_STING.movement_speed))),
        hp_regen_amp_pct: -share(laying.int(&POISON_STING.hp_regen_reduction)),
        ..StatDelta::ZERO
    })
}

/// The slow and the cut of healing the Poison Sting of Venomancer's attacks lays.
pub fn poison_sting(laying: &Laying<'_>) -> EffectStat {
    poison_sting_at(laying, 100)
}

/// The same, weaker by the potency the sting of a Plague Ward has.
pub fn poison_sting_ward(laying: &Laying<'_>) -> EffectStat {
    poison_sting_at(
        laying,
        i64::from(laying.int(&PLAGUE_WARD.poison_sting_potency).clamp(0, 100)),
    )
}
