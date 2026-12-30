//! Lina (`npc_dota_hero_lina`) abilities: Dragon Slave, Light Strike Array, Fiery Soul,
//! Flame Cloak (Scepter), Slow Burn (innate), and Laguna Blade (with Shard Supercharged).

use dotaoss_proto::EffectId;

use crate::game::AbilityBook;

/// Maximum concurrent independent Slow Burn periodic debuffs per target (bounded DoS cap).
pub const MAX_SLOW_BURN_PER_TARGET: usize = 16;

pub fn fiery_soul_stat_delta(book: &AbilityBook, lvl: usize) -> dotaoss_core::StatDelta {
    let values = |value: &dotaoss_core::Lv, rank: usize| book.lv_talented(value, rank);
    crate::game::World::effect_stat(
        EffectId::LINA_FIERY_SOUL,
        &dotaoss_core::Laying::new(lvl, &values),
    )
    .delta
}
