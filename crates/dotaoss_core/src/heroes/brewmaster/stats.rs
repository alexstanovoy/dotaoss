//! What Brewmaster's effects do to stats.

use super::data::{
    BREWMASTER_CINDER_BREW_V as CINDER_BREW, BREWMASTER_DRUNKEN_BRAWLER_V as DRUNKEN_BRAWLER,
    BREWMASTER_EARTH_SPELL_IMMUNITY as EARTH_ELEMENT_SCRIPT,
    BREWMASTER_EARTH_SPELL_IMMUNITY_V as EARTH_ELEMENT, BREWMASTER_FIRE_PHASE_V as FIRE_PHASE,
    BREWMASTER_LIQUID_COURAGE as LIQUID_COURAGE_SCRIPT,
    BREWMASTER_LIQUID_COURAGE_V as LIQUID_COURAGE, BREWMASTER_STORM_WIND_WALK_V as WIND_WALK,
    BREWMASTER_THUNDER_CLAP_V as THUNDER_CLAP,
};
use crate::effect_stat::effect_forms;
use crate::{EffectStat, Laying, StatDelta, percent_to_bp};

effect_forms! {
    /// Drunken Brawler's stance, and whether Brewed Up strengthens it.
    DrunkenBrawlerForm {
        Earth,
        Storm,
        Fire,
        EarthBrewedUp,
        StormBrewedUp,
        FireBrewedUp,
    }
}

impl DrunkenBrawlerForm {
    /// The stance counted from Earth, brewed up or not; Earth for a stance past Fire.
    pub const fn stance(stance: u8, brewed: bool) -> Self {
        match (stance, brewed) {
            (1, false) => Self::Storm,
            (2, false) => Self::Fire,
            (0, true) => Self::EarthBrewedUp,
            (1, true) => Self::StormBrewedUp,
            (2, true) => Self::FireBrewedUp,
            _ => Self::Earth,
        }
    }
}

effect_forms! {
    /// Liquid Courage as its damage trigger opens it, or as the Shard's drink, which adds its
    /// regeneration.
    LiquidCourageForm {
        Triggered,
        Drunk,
    }
}

/// Thunder Clap's slow.
pub fn thunder_clap(laying: &Laying<'_>) -> EffectStat {
    EffectStat::of(StatDelta {
        move_speed_bp: percent_to_bp(-(laying.int(&THUNDER_CLAP.movement_slow) as i16)),
        attack_speed: -(laying.int(&THUNDER_CLAP.attack_speed_slow) as i16),
        ..StatDelta::ZERO
    })
}

/// Cinder Brew's slow.
pub fn cinder_brew(laying: &Laying<'_>) -> EffectStat {
    EffectStat::of(StatDelta {
        move_speed_bp: percent_to_bp(
            -(laying.int(&CINDER_BREW.movement_slow).clamp(0, 100) as i16),
        ),
        ..StatDelta::ZERO
    })
}

/// Drunken Brawler's stance: Earth's armor and magic resistance, Storm's evasion and haste,
/// Fire's attack speed; Brewed Up strengthens each by its bonus.
pub fn drunken_brawler(laying: &Laying<'_>) -> EffectStat {
    use DrunkenBrawlerForm as F;
    let form = laying.form::<F>();
    let pct = if matches!(form, F::Earth | F::Storm | F::Fire) {
        100
    } else {
        100 + laying.int(&DRUNKEN_BRAWLER.brewed_up_bonus)
    };
    let value = |value| (laying.int(value) * pct / 100) as i16;
    EffectStat::of(match form {
        F::Earth | F::EarthBrewedUp => StatDelta {
            magic_resist_pct: value(&DRUNKEN_BRAWLER.magic_resist),
            armor_tenths: (i64::from(laying.value(&DRUNKEN_BRAWLER.bonus_armor).0) * i64::from(pct)
                / 10_000) as i16,
            ..StatDelta::ZERO
        },
        F::Storm | F::StormBrewedUp => StatDelta {
            evasion_pct: value(&DRUNKEN_BRAWLER.dodge_chance),
            move_speed_bp: percent_to_bp(value(&DRUNKEN_BRAWLER.bonus_move_speed)),
            ..StatDelta::ZERO
        },
        // The Fire stance's crit rolls on attack; its attack speed is a stat.
        F::Fire | F::FireBrewedUp => StatDelta {
            attack_speed: value(&DRUNKEN_BRAWLER.attack_speed),
            ..StatDelta::ZERO
        },
    })
}

/// Liquid Courage's status resistance, its speed, which toggles every phase between its top and
/// a slow, and with the Shard's drink the regeneration of a share of the wearer's maximum
/// health. It keeps its status resistance, top speed and regeneration.
pub fn liquid_courage(laying: &Laying<'_>) -> EffectStat {
    let regen_pct = laying.kept(2).map_or_else(
        || {
            if laying.form::<LiquidCourageForm>() == LiquidCourageForm::Drunk {
                laying.int(&LIQUID_COURAGE.max_hp_regen) as i16 * 100
            } else {
                0
            }
        },
        |kept| kept as i16,
    );
    let phase = LIQUID_COURAGE_SCRIPT
        .value("speed_toggle_time")
        .first()
        .secs()
        .ticks();
    let move_speed_pct = if phase > 0 && (laying.age.0 / phase) % 2 == 1 {
        -(LIQUID_COURAGE_SCRIPT.value("min_speed").first().int() as i16)
    } else {
        laying.kept_or(1, &LIQUID_COURAGE.max_speed) as i16
    };
    EffectStat::of(StatDelta {
        status_resist_pct: laying.kept_or(0, &LIQUID_COURAGE.status_resist) as i16,
        move_speed_bp: percent_to_bp(move_speed_pct),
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

/// The Storm Brewling's Wind Walk: bonus movement speed.
pub fn wind_walk(laying: &Laying<'_>) -> EffectStat {
    EffectStat::of(StatDelta {
        move_speed_bp: percent_to_bp(laying.int(&WIND_WALK.bonus_movement_speeed) as i16),
        ..StatDelta::ZERO
    })
}
