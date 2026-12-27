//! World-level deterministic state for active item mechanics (Manta Style splits, Meteor Hammer /
//! Starforge channels & impacts, Aeon Disk / Mjollnir / Echo Strike / Phylactery proc counters and
//! passive cooldowns). Contributes zero bytes to `World`'s state hash when empty.

use dotaoss_proto::{ItemId, SlotId, Team, Vec2};

use crate::engine::{Fnv, Specimen, StateHash};
use crate::game::{Entity, IdleState};

/// Maximum pending Meteor Hammer / Starforge drops across a match (bounded DoS cap).
pub const MAX_PENDING_METEORS: usize =
    dotaoss_proto::limits::MAX_SEATS * dotaoss_proto::limits::MAX_SEATS;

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

/// Item reactive proc counters and passive proc cooldowns (Aeon Disk escalating cooldown procs,
/// Mjollnir Static Charge draws, Echo Strike cooldowns, Phylactery / Caduceus cooldowns).
/// Emits zero bytes to `StateHash` when empty.
#[derive(Clone, Debug, Default, PartialEq, Eq, Specimen, IdleState)]
pub struct ItemProcCounterState {
    pub aeon_procs: Vec<AeonProcCount>,
    /// Holders rolled in the latest tick with a Static Charge roll; older ticks are dropped.
    pub static_charge_draws: Vec<StaticChargeDraws>,
    /// Per-entity passive Echo Strike (Echo Sabre / Harpoon) remaining cooldown ticks.
    pub echo_cooldowns: Vec<(Entity, u32)>,
    /// Per-entity passive Phylactery / Caduceus cooldowns: `(entity, enemy_cd, ally_cd)`.
    pub spell_proc_cooldowns: Vec<(Entity, u32, u32)>,
}

impl StateHash for ItemProcCounterState {
    fn state_hash(&self, fnv: &mut Fnv) {
        // Preserve the pinned `0xa5` layout for passive item proc cooldowns when zones are idle.
        if !self.echo_cooldowns.is_empty() || !self.spell_proc_cooldowns.is_empty() {
            fnv.u8(0xa5);
            fnv.u32(0);
            fnv.u32(0);
            fnv.u32(self.echo_cooldowns.len() as u32);
            for &(entity, cd) in &self.echo_cooldowns {
                entity.state_hash(fnv);
                fnv.u32(cd);
            }
            fnv.u32(self.spell_proc_cooldowns.len() as u32);
            for &(entity, enemy_cd, ally_cd) in &self.spell_proc_cooldowns {
                entity.state_hash(fnv);
                fnv.u32(enemy_cd);
                fnv.u32(ally_cd);
            }
        }
        if !self.aeon_procs.is_empty() {
            fnv.u8(0xc3);
            self.aeon_procs.state_hash(fnv);
        }
        if !self.static_charge_draws.is_empty() {
            fnv.u8(0xc4);
            self.static_charge_draws.state_hash(fnv);
        }
    }
}
