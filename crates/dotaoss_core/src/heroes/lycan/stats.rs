//! What Lycan's effects do to stats.

use super::data::{
    LYCAN_FERAL_IMPULSE_V as FERAL_IMPULSE, LYCAN_HOWL_V as HOWL,
    LYCAN_SUMMON_WOLVES_CRITICAL_STRIKE_V as WOLF_CRIPPLE,
    LYCAN_SUMMON_WOLVES_HIGHTAIL_V as WOLF_HIGHTAIL,
};
use crate::{EffectStat, Laying, StatDelta, percent_to_bp, tenths_to_hundredths};

/// Howl's cut of armor and attack damage: of all the damage the victim deals once Lycan holds
/// the talent that makes it total, of the damage of its attacks before.
pub fn howl(laying: &Laying<'_>) -> EffectStat {
    let damage_cut = -(laying.int(&HOWL.attack_damage_reduction) as i16);
    let armor_tenths = -(laying.int(&HOWL.armor) * 10) as i16;
    EffectStat::of(if laying.int(&HOWL.total_attack_damage_reduction) > 0 {
        StatDelta {
            armor_tenths,
            outgoing_damage_pct: damage_cut,
            ..StatDelta::ZERO
        }
    } else {
        StatDelta {
            armor_tenths,
            damage_bp: percent_to_bp(damage_cut),
            ..StatDelta::ZERO
        }
    })
}

/// The damage and the health regeneration Feral Impulse gives his units.
pub fn feral_impulse(laying: &Laying<'_>) -> EffectStat {
    EffectStat::of(StatDelta {
        damage_bp: percent_to_bp(laying.int(&FERAL_IMPULSE.bonus_damage) as i16),
        hp_regen_hundredths: tenths_to_hundredths(
            (laying.int(&FERAL_IMPULSE.bonus_hp_regen) * 10) as i16,
        ),
        ..StatDelta::ZERO
    })
}

/// A wolf's Hightail: evasion and attack speed.
pub fn wolf_hightail(laying: &Laying<'_>) -> EffectStat {
    EffectStat::of(StatDelta {
        evasion_pct: laying.int(&WOLF_HIGHTAIL.evasion) as i16,
        attack_speed: laying.int(&WOLF_HIGHTAIL.bonus_attack_speed) as i16,
        ..StatDelta::ZERO
    })
}

/// The slow a wolf's maiming strike leaves on movement and attack speed.
pub fn wolf_cripple(laying: &Laying<'_>) -> EffectStat {
    EffectStat::of(StatDelta {
        move_speed_bp: percent_to_bp((-laying.int(&WOLF_CRIPPLE.maim_movement_speed)) as i16),
        attack_speed: (-laying.int(&WOLF_CRIPPLE.maim_attack_speed)) as i16,
        ..StatDelta::ZERO
    })
}
