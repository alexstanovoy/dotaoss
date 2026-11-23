use bota_proto::SlotId;

use crate::engine::state_hash;
use crate::game::Entity;

/// Active Mana Drain channel state on Lion.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ManaDrainState {
    pub targets: Vec<Entity>,
    pub ally: bool,
    pub level: u8,
    pub break_distance: i32,
    pub mana_per_sec: i32,
    pub slow_pct: i32,
    pub ticks_elapsed: u32,
    pub max_ticks: u32,
}

state_hash!(ManaDrainState {
    targets,
    ally,
    level,
    break_distance,
    mana_per_sec,
    slow_pct,
    ticks_elapsed,
    max_ticks
});

/// Enemy hero seats killed or assisted by Lion that are currently dead (for To Hell).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ToHellVictims {
    pub dead_seats: Vec<SlotId>,
}

state_hash!(ToHellVictims { dead_seats });
