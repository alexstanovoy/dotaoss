//! Lina (`npc_dota_hero_lina`) abilities: Dragon Slave, Light Strike Array, Fiery Soul,
//! Flame Cloak (Scepter), Slow Burn (innate), and Laguna Blade (with Shard Supercharged).

/// Maximum concurrent independent Slow Burn periodic debuffs per target (bounded DoS cap).
pub const MAX_SLOW_BURN_PER_TARGET: usize = 16;
