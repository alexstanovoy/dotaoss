use dotaoss_proto::SlotId;

use crate::engine::{Specimen, StateHash};
use crate::game::Entity;

/// One active Mana Drain channel on Lion, keyed by cast instance (`0` = primary).
#[derive(Clone, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct ManaDrainChannel {
    pub instance: u32,
    pub targets: Vec<Entity>,
    pub ally: bool,
    pub level: u8,
    pub break_distance: i32,
    pub mana_per_sec: i32,
    pub slow_pct: i32,
    pub ticks_elapsed: u32,
    pub max_ticks: u32,
}

/// Active Mana Drain channels on Lion (primary + any concurrent Soulbind / reflected instance).
#[derive(Clone, Debug, Default, PartialEq, Eq, StateHash, Specimen)]
pub struct ManaDrainState {
    pub channels: Vec<ManaDrainChannel>,
}

/// Enemy hero seats killed or assisted by Lion that are currently dead (for To Hell).
#[derive(Clone, Debug, Default, PartialEq, Eq, StateHash, Specimen)]
pub struct ToHellVictims {
    pub dead_seats: Vec<SlotId>,
}
