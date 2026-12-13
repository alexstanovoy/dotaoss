//! A travelling area effect, including the targets already reached by this cast.

use dotaoss_proto::{Fixed, ItemId, Team, Vec2};
use std::collections::BTreeSet;

use crate::engine::{Entity, Specimen, StateHash};

#[derive(Clone, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct AreaWave {
    pub owner: Entity,
    pub item: ItemId,
    pub side: Team,
    pub at: Vec2,
    pub elapsed: u32,
    pub max_radius: Fixed,
    pub damage_amp_bp: i32,
    pub struck: BTreeSet<Entity>,
}
