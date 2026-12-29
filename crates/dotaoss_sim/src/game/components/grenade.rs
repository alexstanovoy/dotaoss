//! A Blood Grenade in flight, and what each side's shop has left of an item
//! sold from a limited stock.

use dotaoss_proto::{Fixed, ItemId, Team, Vec2};

use crate::engine::Entity;
use crate::engine::{Specimen, StateHash};

/// A Blood Grenade on its way to the spot it was thrown at.
///
/// It carries a [`Transform`] for where it is and a team of its own; whoever
/// threw it may be gone by the time it lands.
///
/// [`Transform`]: crate::game::Transform
#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct Grenade {
    pub owner: Entity,
    /// The item it was thrown with.
    pub item: ItemId,
    /// Where it lands.
    pub aim: Vec2,
    /// Blast radius snapshotted at throw time (with the thrower's cast-time AoE bonuses).
    pub reach: Fixed,
}

/// What one side's shop has left of one item sold from a limited stock.
#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct ShopStock {
    pub team: Team,
    pub item: ItemId,
    /// How many may be bought right now.
    pub left: u8,
    /// Ticks until it gains one more. Zero while it holds its most.
    pub restock_left: u32,
}
