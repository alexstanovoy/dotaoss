//! Techies (`npc_dota_hero_techies`) abilities: Sticky Bomb, Reactive Tazer (+ Detonate),
//! Blast Off!, Proximity Mines, Minefield Sign (Scepter), and Mutually Assured Destruction
//! (Innate + Shard + Focused Detonate).

use dotaoss_core::heroes::techies::MAD_BARREL_UNIT;
use dotaoss_proto::Vec2;

use crate::engine::{Entity, Specimen, StateHash};
use crate::game::{IdleState, MadBarrel, World};

/// Hard per-owner cap on active Sticky Bombs in flight/countdown.
pub const MAX_STICKY_BOMBS_PER_OWNER: usize = 8;
/// Hard per-owner cap on active Proximity Mines.
pub const MAX_PROXIMITY_MINES_PER_OWNER: usize = 20;
// A planted barrel uses the standard invisibility and true-sight rules.
pub static CONCEALED_MAD_BARREL: dotaoss_core::UnitDef = MAD_BARREL_UNIT.with_hides(true);

/// Hard per-owner cap on active M.A.D. death barrels.
pub const MAX_MAD_DEATH_BARRELS_PER_OWNER: usize = 2;

#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct StickyBombFlight {
    pub owner: Entity,
    pub pos: Vec2,
    pub destination: Vec2,
    pub victim: Option<Entity>,
    pub flight_ticks: u16,
    pub pre_chase_ticks: u16,
    pub chase_ticks: u16,
    pub latched: bool,
    pub countdown_ticks: u16,
    pub level: u8,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct BlastOffLeap {
    pub caster: Entity,
    pub start: Vec2,
    pub dest: Vec2,
    pub total_ticks: u16,
    pub done_ticks: u16,
    pub level: u8,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct ProximityMine {
    pub unit: Entity,
    pub owner: Entity,
    pub level: u8,
    pub arm_ticks: u16,
    pub priming_ticks: u16,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct SignMoveTrack {
    pub unit: Entity,
    pub last_pos: Vec2,
    pub accum_dist: i32,
}
#[derive(Clone, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct MinefieldSign {
    pub owner: Entity,
    pub pos: Vec2,
    pub lifetime_ticks: u32,
    pub active_ticks: Option<u32>,
    pub tracked: Vec<SignMoveTrack>,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct TazerTracker {
    pub bearer: Entity,
    pub caster: Entity,
    pub level: u8,
}
/// Match-scoped deterministic runtime state for Techies; emits 0 bytes to `StateHash` when empty.
#[derive(Clone, Debug, Default, PartialEq, Eq, Specimen, IdleState, StateHash)]
pub struct TechiesState {
    #[state_hash(ext = 0x4a)]
    pub sticky_bombs: Vec<StickyBombFlight>,
    #[state_hash(ext = 0x4b)]
    pub blast_offs: Vec<BlastOffLeap>,
    #[state_hash(ext = 0x4c)]
    pub proximity_mines: Vec<ProximityMine>,
    #[state_hash(ext = 0x4e)]
    pub minefield_signs: Vec<MinefieldSign>,
    #[state_hash(ext = 0x4f)]
    pub mad_barrels: Vec<MadBarrel>,
    #[state_hash(ext = 0x50)]
    pub tazer_trackers: Vec<TazerTracker>,
}

impl World {
    /// Whether `caster` currently has an active Reactive Tazer buff out on any bearer.
    pub fn has_active_reactive_tazer(&self, caster: Entity) -> bool {
        self.techies
            .tazer_trackers
            .iter()
            .any(|tracker| tracker.caster == caster)
    }
    /// Whether `caster` currently has a planted Shard M.A.D. barrel alive.
    pub fn has_planted_mad_barrel(&self, caster: Entity) -> bool {
        self.techies
            .mad_barrels
            .iter()
            .any(|b| b.owner == caster && b.unit.is_some_and(|u| self.alive(u)))
    }
}
