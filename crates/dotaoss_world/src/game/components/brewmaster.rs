//! World-level deterministic state for Brewmaster: Drunken Brawler stances, Liquid Courage
//! damage windows, Cinder Brew barrels in flight, and Primal Splits about to happen.
//! Contributes zero bytes to `World`'s state hash when empty.

use dotaoss_proto::Vec2;

use crate::engine::{Specimen, StateHash};
use crate::game::Entity;

/// Hard match-wide cap on each kind of Brewmaster entry.
pub const MAX_BREWMASTER_ENTRIES: usize = 64;

/// The Drunken Brawler stances, in the order the active cycles them: Earth, Storm and Fire, the
/// three value groups of `npc_dota_hero_brewmaster.txt` (build 6997 has no fourth).
pub const BRAWLER_STANCES: u8 = 3;

/// One Drunken Brawler's stance and its Brewed Up timers.
#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct BrawlerStance {
    pub hero: Entity,
    /// Earth, Storm, Fire: zero to two.
    pub stance: u8,
    pub brewed_until: u32,
    pub hangover_until: u32,
}

/// Damage counted toward Liquid Courage, grouped by simulation tick.
#[derive(Clone, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct CourageWindow {
    pub hero: Entity,
    pub samples: std::collections::VecDeque<(u32, dotaoss_proto::Fixed)>,
    pub window_until: u32,
    pub ready_at: u32,
}

/// A Cinder Brew barrel rolling from where it was thrown to where it spills.
#[derive(Clone, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct CinderBarrel {
    pub caster: Entity,
    pub position: Vec2,
    pub at: Vec2,
    pub level: u8,
    pub doused: Vec<Entity>,
    pub struck: Vec<Entity>,
}

/// A Primal Split between its cast and the Brewlings stepping out.
#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct PendingSplit {
    pub hero: Entity,
    pub at_tick: u32,
    pub level: u8,
}

/// Match-scoped Brewmaster runtime state. Emits zero bytes to `StateHash` when empty.
#[derive(Clone, Debug, Default, PartialEq, Eq, Specimen, StateHash)]
#[state_hash(ext = 0x97)]
pub struct BrewmasterState {
    pub stances: Vec<BrawlerStance>,
    pub courage: Vec<CourageWindow>,
    pub barrels: Vec<CinderBarrel>,
    pub splits: Vec<PendingSplit>,
}

impl BrewmasterState {
    pub fn is_idle(&self) -> bool {
        let Self {
            stances,
            courage,
            barrels,
            splits,
        } = self;
        stances.is_empty() && courage.is_empty() && barrels.is_empty() && splits.is_empty()
    }
}
