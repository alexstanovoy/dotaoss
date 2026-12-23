//! What Tusk's effects do to stats.

use super::data::{
    TUSK_BITTER_CHILL_V as BITTER_CHILL, TUSK_DRINKING_BUDDIES_V as DRINKING_BUDDIES,
    TUSK_ICE_SHARDS_V as ICE_SHARDS, TUSK_TAG_TEAM_V as TAG_TEAM,
    TUSK_WALRUS_KICK_V as WALRUS_KICK,
};
use crate::{EffectStat, Laying, StatDelta, percent_to_bp};

/// The speed and armor Drinking Buddies gives the pair it pulls together.
pub fn drinking_buddies(laying: &Laying<'_>) -> EffectStat {
    EffectStat::of(StatDelta {
        move_speed_bp: laying.value(&DRINKING_BUDDIES.movespeed_bonus).hundredths(),
        armor_tenths: (laying.int(&DRINKING_BUDDIES.armor_bonus) * 10).clamp(-1000, 1000) as i16,
        ..StatDelta::ZERO
    })
}

/// The slow a Walrus Kick lays.
pub fn walrus_kick_slow(laying: &Laying<'_>) -> EffectStat {
    EffectStat::of(StatDelta {
        move_speed_bp: percent_to_bp(-(laying.int(&WALRUS_KICK.move_slow).clamp(0, 100) as i16)),
        ..StatDelta::ZERO
    })
}

/// The slow Tag Team lays on the enemies it passes.
pub fn tag_team_slow(laying: &Laying<'_>) -> EffectStat {
    EffectStat::of(StatDelta {
        move_speed_bp: percent_to_bp(-(laying.int(&TAG_TEAM.movement_slow).clamp(0, 100) as i16)),
        ..StatDelta::ZERO
    })
}

/// The slow the ground under the Shard's Ice Shards lays.
pub fn ice_shards_slow(laying: &Laying<'_>) -> EffectStat {
    EffectStat::of(StatDelta {
        move_speed_bp: percent_to_bp(
            -(laying.int(&ICE_SHARDS.aghs_shard_move_slow).clamp(0, 100) as i16),
        ),
        ..StatDelta::ZERO
    })
}

/// The attack speed Bitter Chill takes from the enemy heroes near its carrier.
pub fn bitter_chill_slow(laying: &Laying<'_>) -> EffectStat {
    EffectStat::of(StatDelta {
        attack_speed: -(laying.int(&BITTER_CHILL.attack_speed_slow).clamp(0, 500) as i16),
        ..StatDelta::ZERO
    })
}
