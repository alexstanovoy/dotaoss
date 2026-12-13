//! World-level deterministic state for Meepo's Earthbind nets in flight and Shard carries. The clones of Divided
//! We Stand live in the specialist body, inventory and linked-death tables. Contributes zero
//! bytes to `World`'s state hash when empty.

use dotaoss_proto::Vec2;

use crate::engine::{Specimen, StateHash};
use crate::game::Entity;

/// Hard match-wide cap on Earthbind nets in flight, and on Shard carries.
pub const MAX_EARTHBIND_NETS: usize = 64;

/// An Earthbind net on its way to where it was thrown.
#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct EarthbindNet {
    pub caster: Entity,
    pub at: Vec2,
    pub lands_at: u32,
    pub level: u8,
}

/// A Shard Meepo carrying a unit until it flings or drops it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct FlingHold {
    pub carrier: Entity,
    pub carried: Entity,
    pub until: u32,
}

/// Shared Geomancy terrain stacks active on a Meepo body: each living, unbroken Meepo body
/// of the seat contributes its own terrain bonus to every sibling body.
#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct GeomancyStacks {
    pub unit: Entity,
    pub dirt: u8,
    pub trees: u8,
}

/// Match-scoped Meepo runtime state. Emits zero bytes to `StateHash` when empty.
#[derive(Clone, Debug, Default, PartialEq, Eq, Specimen, StateHash)]
#[state_hash(ext = 0x98)]
pub struct MeepoState {
    pub nets: Vec<EarthbindNet>,
    pub holds: Vec<FlingHold>,
    pub geomancy: Vec<GeomancyStacks>,
}

impl MeepoState {
    pub fn is_idle(&self) -> bool {
        let Self {
            nets,
            holds,
            geomancy,
        } = self;
        nets.is_empty() && holds.is_empty() && geomancy.is_empty()
    }

    pub fn geomancy_of(&self, unit: Entity) -> Option<GeomancyStacks> {
        self.geomancy
            .iter()
            .find(|entry| entry.unit == unit)
            .copied()
    }
}
