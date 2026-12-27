//! Bounty Hunter (`npc_dota_hero_bounty_hunter`) abilities: Shuriken Toss, Jinada,
//! Shadow Walk, Friendly Shadow (Shard), Big Game Hunter (innate), and Track.

use dotaoss_core::ModFlags;

/// What Shadow Walk adds to a walker once it has faded.
pub const FADED_FLAGS: ModFlags = ModFlags::INVISIBLE.and(ModFlags::PHASED);
