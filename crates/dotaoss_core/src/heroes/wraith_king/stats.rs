//! What Wraith King's effects do to stats.

use super::data::{
    SKELETON_KING_HELLFIRE_BLAST_V as HELLFIRE_BLAST,
    SKELETON_KING_REINCARNATION_V as REINCARNATION,
    SKELETON_KING_VAMPIRIC_SPIRIT_V as VAMPIRIC_SPIRIT,
};
use crate::{EffectStat, Laying, StatDelta, percent_to_bp};

/// The slow the burn of a Wraithfire Blast lays.
pub fn wraithfire_blast_dot(laying: &Laying<'_>) -> EffectStat {
    EffectStat::of(StatDelta {
        move_speed_bp: percent_to_bp(laying.int(&HELLFIRE_BLAST.blast_slow) as i16),
        ..StatDelta::ZERO
    })
}

/// The attack speed and speed a Wraithfire Blast gives the skeletons it sends on its target.
/// Dota's script holds neither number.
pub fn wraithfire_blast_skeleton_buff(_laying: &Laying<'_>) -> EffectStat {
    EffectStat::of(StatDelta {
        attack_speed: 25,
        move_speed: 25,
        ..StatDelta::ZERO
    })
}

/// The slow of movement and attacks the enemies around a Reincarnation take.
pub fn reincarnate_slow(laying: &Laying<'_>) -> EffectStat {
    EffectStat::of(StatDelta {
        move_speed_bp: percent_to_bp(laying.int(&REINCARNATION.movespeed) as i16),
        attack_speed: laying.int(&REINCARNATION.attackslow) as i16,
        ..StatDelta::ZERO
    })
}

/// The attack speed and speed of a hero that fights on as a wraith.
pub fn wraith_delay(laying: &Laying<'_>) -> EffectStat {
    EffectStat::of(StatDelta {
        attack_speed: laying.int(&VAMPIRIC_SPIRIT.scepter_attack_speed) as i16,
        move_speed_bp: percent_to_bp(laying.int(&VAMPIRIC_SPIRIT.scepter_move_speed_pct) as i16),
        ..StatDelta::ZERO
    })
}
