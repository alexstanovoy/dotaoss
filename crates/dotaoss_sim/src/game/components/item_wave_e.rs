//! World-level deterministic state for Item Wave E (Manta Style splits, Meteor Hammer /
//! Starforge channels & impacts, Aeon Disk escalating proc counts). Contributes zero bytes to
//! `World`'s state hash when empty.

use dotaoss_proto::{ItemId, SlotId, Team, Vec2};

use crate::engine::{Specimen, StateHash};
use crate::game::{Entity, IdleState};

/// Maximum pending Meteor Hammer / Starforge drops across a match (bounded DoS cap).
pub const MAX_PENDING_METEORS: usize = 64;

/// A pending Manta Style split waiting its `0.1s` (`3` tick) invulnerability window.
#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct MantaSplit {
    pub hero: Entity,
    pub land_tick: u32,
}

/// Tracks an illusion spawned by Manta Style so recasting Manta replaces only Manta illusions.
#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct MantaIllusion {
    pub owner: Entity,
    pub illusion: Entity,
}

/// An active Meteor Hammer or Starforge channel storing the aimed ground point.
#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct ChannelingMeteor {
    pub caster: Entity,
    pub item: ItemId,
    pub at: Vec2,
    pub radius: i32,
    pub impact_hp_pct: i32,
}

/// A meteor scheduled to apply its payload after the cast.
#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct PendingMeteor {
    pub caster: Entity,
    pub team: Team,
    pub land_tick: u32,
    pub payload: MeteorPayload,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub enum MeteorPayload {
    #[state_hash(tag = 0)]
    Item {
        item: ItemId,
        at: Vec2,
        radius: i32,
        impact_hp_pct: i32,
    },
    #[state_hash(tag = 1)]
    #[allow(
        dead_code,
        reason = "legacy StateHash tag 1 retained for Specimen coverage"
    )]
    Starfall { target: Entity, damage: i32 },
}

/// Per-seat Aeon Disk Combo Breaker proc count (`0..=3`, indexing escalating cooldowns).
#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct AeonProcCount {
    pub slot: SlotId,
    pub procs: u8,
}

/// The Static Charge draws already taken from one holder's stream in the tick of `tick`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct StaticChargeDraws {
    pub holder: Entity,
    pub tick: u32,
    pub drawn: u8,
}

/// Manta Style pending splits and active illusions. Emits zero bytes to `StateHash` when empty.
#[derive(Clone, Debug, Default, PartialEq, Eq, Specimen, StateHash, IdleState)]
pub struct MantaState {
    #[state_hash(ext = 0xbe)]
    pub splits: Vec<MantaSplit>,
    #[state_hash(ext = 0xbf)]
    pub illusions: Vec<MantaIllusion>,
}

/// Active Meteor Hammer / Starforge ground channels. Emits zero bytes to `StateHash` when empty.
#[derive(Clone, Debug, Default, PartialEq, Eq, Specimen, StateHash, IdleState)]
pub struct MeteorChannelState {
    #[state_hash(ext = 0xc0)]
    pub channeling: Vec<ChannelingMeteor>,
}

/// Item reactive proc counters (Aeon Disk escalating cooldown procs, Mjollnir Static Charge draws).
/// Emits zero bytes to `StateHash` when empty.
#[derive(Clone, Debug, Default, PartialEq, Eq, Specimen, StateHash, IdleState)]
pub struct ItemProcCounterState {
    #[state_hash(ext = 0xc3)]
    pub aeon_procs: Vec<AeonProcCount>,
    /// Holders rolled in the latest tick with a Static Charge roll; older ticks are dropped.
    #[state_hash(ext = 0xc4)]
    pub static_charge_draws: Vec<StaticChargeDraws>,
}
