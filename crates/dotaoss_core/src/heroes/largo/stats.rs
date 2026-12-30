//! What Largo's effects do to stats.

use super::data::{
    LARGO_AMPHIBIAN_RHAPSODY_V as AMPHIBIAN_RHAPSODY, LARGO_CATCHY_LICK_V as CATCHY_LICK,
    LARGO_FROGSTOMP_V as FROGSTOMP, LARGO_SONG_DOUBLE_TIME_V as DOUBLE_TIME,
    LARGO_SONG_FIGHT_SONG_V as FIGHT_SONG,
};
use crate::{EffectStat, Laying, StatDelta, percent_to_bp, stat_points};

/// The health regeneration Catchy Lick's dispel gives Largo.
pub fn catchy_lick_buff(laying: &Laying<'_>) -> EffectStat {
    EffectStat::of(StatDelta {
        hp_regen_hundredths: laying.value(&CATCHY_LICK.dispel_hp_regen).0 / 10,
        ..StatDelta::ZERO
    })
}

/// Frogstomp's slow.
pub fn frogstomp_slow(laying: &Laying<'_>) -> EffectStat {
    EffectStat::of(StatDelta {
        move_speed_bp: percent_to_bp(-(laying.int(&FROGSTOMP.slow) as i16)),
        ..StatDelta::ZERO
    })
}

/// The armor of a Groovin stack: each stack gives it, and the laying's stacks multiply it.
pub fn groovin(laying: &Laying<'_>) -> EffectStat {
    EffectStat::of(
        StatDelta {
            armor_tenths: (laying.int(&AMPHIBIAN_RHAPSODY.armor_per_stack) * 10) as i16,
            ..StatDelta::ZERO
        }
        .scaled(laying.stacks),
    )
}

/// The share of Largo's Groovin armor his allies in reach get, for the stacks he holds.
pub fn groovin_ally_armor(laying: &Laying<'_>) -> EffectStat {
    let armor = laying.int(&AMPHIBIAN_RHAPSODY.armor_per_stack);
    let share = laying.int(&AMPHIBIAN_RHAPSODY.armor_ally_pct);
    EffectStat::of(StatDelta {
        armor_tenths: stat_points(laying.stacked(armor * 10 * share) / 100),
        ..StatDelta::ZERO
    })
}

/// Fight Song's spell amplification.
pub fn fight_song_buff(laying: &Laying<'_>) -> EffectStat {
    EffectStat::of(StatDelta {
        spell_amp_pct: laying.int(&FIGHT_SONG.spell_amp_bonus) as i16,
        ..StatDelta::ZERO
    })
}

/// Double Time's haste.
pub fn double_time_buff(laying: &Laying<'_>) -> EffectStat {
    EffectStat::of(StatDelta {
        move_speed_bp: laying.value(&DOUBLE_TIME.movespeed_bonus_burst).0 / 10,
        ..StatDelta::ZERO
    })
}

/// Double Time's slow resistance.
pub fn double_time_slowres(laying: &Laying<'_>) -> EffectStat {
    EffectStat {
        slow_resist_bp: laying.int(&DOUBLE_TIME.slow_resistance) * 100,
        ..EffectStat::ZERO
    }
}
