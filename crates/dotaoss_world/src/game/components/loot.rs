use dotaoss_proto::Team;

use crate::engine::{Specimen, StateHash};
use crate::game::ItemStack;

/// The stack an entity that is a ground item holds, whole but marked
/// touched. The entity has no team, no health and no hull, and lies there
/// until somebody takes it.
///
/// The second field is the side a ground item that lights its spot (Gem of
/// True Sight) lights it for: the team of the unit that last dropped it, by
/// hand or by dying, whoever bought it. None for every other ground item.
#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct Loot(pub ItemStack, #[state_hash(ext = 0x01)] pub Option<Team>);
