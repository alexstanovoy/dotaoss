//! Drow Ranger (`npc_dota_hero_drow_ranger`) abilities: Frost Arrows, Gust, Multishot,
//! Glacier (Shard), Precision Aura (innate), and Marksmanship.

use dotaoss_core::StatDelta;
use dotaoss_proto::{EffectId as Ef, Fixed};

use crate::engine::Entity;

/// The agility Precision Aura of `owner` gives `target` this tick: in whole points, and exactly.
pub struct AgilityGrant {
    pub target: Entity,
    pub owner: Entity,
    pub delta: StatDelta,
    pub exact: Fixed,
}

/// Percentage move-speed delta while Drow Ranger's Multishot buff is active.
/// `multishot_movespeed` in KV is the movement speed penalty percent (`35` -> `-35%`, i.e. 65% speed).
pub fn multishot_move_speed_delta(effect: Ef) -> Option<i32> {
    if effect != Ef::MULTISHOT_CHANNEL {
        return None;
    }
    let penalty = dotaoss_core::heroes::drow_ranger::data::DROW_RANGER_MULTISHOT_V
        .multishot_movespeed
        .first()
        .int()
        .clamp(0, 100);
    Some(-penalty)
}
