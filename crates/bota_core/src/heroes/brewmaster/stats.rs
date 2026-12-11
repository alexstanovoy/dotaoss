//! What Brewmaster's effects do to stats.

use super::data::{
    BREWMASTER_CINDER_BREW_V as CINDER_BREW, BREWMASTER_DRUNKEN_BRAWLER_V as DRUNKEN_BRAWLER,
    BREWMASTER_EARTH_SPELL_IMMUNITY as EARTH_ELEMENT_SCRIPT,
    BREWMASTER_EARTH_SPELL_IMMUNITY_V as EARTH_ELEMENT, BREWMASTER_FIRE_PHASE_V as FIRE_PHASE,
    BREWMASTER_LIQUID_COURAGE_V as LIQUID_COURAGE, BREWMASTER_THUNDER_CLAP_V as THUNDER_CLAP,
};
use crate::{EffectStat, Laying, StatDelta};

/// The form bit of a Drunken Brawler stance strengthened by Brewed Up; the stance (Earth, Storm,
/// Fire) is the form's other bits.
pub const BREWED_UP: u8 = 0x80;

/// The form of Liquid Courage drunk with the Shard, which adds its regeneration.
pub const COURAGE_DRUNK: u8 = 1;

/// Thunder Clap's slow.
pub fn thunder_clap(laying: &Laying<'_>) -> EffectStat {
    EffectStat::of(StatDelta {
        move_speed_pct: -(laying.int(&THUNDER_CLAP.movement_slow) as i16),
        attack_speed: -(laying.int(&THUNDER_CLAP.attack_speed_slow) as i16),
        ..StatDelta::ZERO
    })
}

/// Cinder Brew's slow.
pub fn cinder_brew(laying: &Laying<'_>) -> EffectStat {
    EffectStat::of(StatDelta {
        move_speed_pct: -(laying.int(&CINDER_BREW.movement_slow).clamp(0, 100) as i16),
        ..StatDelta::ZERO
    })
}

/// Drunken Brawler's stance: Earth's armor and magic resistance, Storm's evasion and haste,
/// Fire's attack speed; Brewed Up strengthens each by its bonus.
pub fn drunken_brawler(laying: &Laying<'_>) -> EffectStat {
    let pct = if laying.form & BREWED_UP == 0 {
        100
    } else {
        100 + laying.int(&DRUNKEN_BRAWLER.brewed_up_bonus)
    };
    let value = |value| (laying.int(value) * pct / 100) as i16;
    EffectStat::of(match laying.form & !BREWED_UP {
        0 => StatDelta {
            magic_resist_pct: value(&DRUNKEN_BRAWLER.magic_resist),
            armor_tenths: (i64::from(laying.value(&DRUNKEN_BRAWLER.bonus_armor).0) * i64::from(pct)
                / 10_000) as i16,
            ..StatDelta::ZERO
        },
        1 => StatDelta {
            evasion_pct: value(&DRUNKEN_BRAWLER.dodge_chance),
            move_speed_pct: value(&DRUNKEN_BRAWLER.bonus_move_speed),
            ..StatDelta::ZERO
        },
        // The Fire stance's crit rolls on attack; its attack speed is a stat.
        2 => StatDelta {
            attack_speed: value(&DRUNKEN_BRAWLER.attack_speed),
            ..StatDelta::ZERO
        },
        _ => StatDelta::ZERO,
    })
}

/// Liquid Courage's status resistance and speed at its top, and with the Shard's drink the
/// regeneration of a share of the wearer's maximum health.
pub fn liquid_courage(laying: &Laying<'_>) -> EffectStat {
    let regen_pct = if laying.form == COURAGE_DRUNK {
        laying.int(&LIQUID_COURAGE.max_hp_regen) as i16 * 100
    } else {
        0
    };
    EffectStat::of(StatDelta {
        status_resist_pct: laying.int(&LIQUID_COURAGE.status_resist) as i16,
        move_speed_pct: laying.int(&LIQUID_COURAGE.max_speed) as i16,
        hp_regen_pct: regen_pct,
        ..StatDelta::ZERO
    })
}

/// The Earth Brewling's Earth Element: magic, status and slow resistance.
pub fn earth_element(laying: &Laying<'_>) -> EffectStat {
    EffectStat {
        delta: StatDelta {
            magic_resist_pct: laying.int(&EARTH_ELEMENT.magic_resist) as i16,
            status_resist_pct: laying.int(&EARTH_ELEMENT.status_resist) as i16,
            ..StatDelta::ZERO
        },
        slow_resist_bp: i32::from(
            EARTH_ELEMENT_SCRIPT
                .value("slow_resist")
                .first()
                .hundredths() as i16,
        ),
        ..EffectStat::ZERO
    }
}

/// The Fire Brewling's Permanent Phase: status resistance.
pub fn permanent_phase(laying: &Laying<'_>) -> EffectStat {
    EffectStat::of(StatDelta {
        status_resist_pct: laying.int(&FIRE_PHASE.status_resistance) as i16,
        ..StatDelta::ZERO
    })
}
