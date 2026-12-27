//! Enigma (`npc_dota_hero_enigma`) abilities: Malefice, Demonic Summoning,
//! Midnight Pulse, Event Horizon (innate), and Black Hole.

use dotaoss_proto::{Fixed, Team, Vec2};

use crate::engine::{Entity, Specimen, StateHash};
use crate::game::IdleState;

pub const MAX_EIDOLONS_PER_OWNER: usize = 18;
pub const MAX_EIDOLONS_GLOBAL: usize = 64;
pub const MAX_BLACK_HOLES: usize = 10;

/// Tracked Eidolon summon for split-after-6-attacks mechanic.
#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct EidolonTrack {
    pub entity: Entity,
    pub owner: Entity,
    pub level: u8,
    pub attacks_done: u8,
    pub split_at: u8,
    pub can_split: bool,
    pub life_extension_ticks: u32,
}

/// Active Black Hole channel state.
#[derive(Clone, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct BlackHoleChannel {
    pub caster: Entity,
    pub team: Team,
    pub center: Vec2,
    pub radius: i32,
    pub pull_per_tick: Fixed,
    pub tick_interval: u16,
    pub next_dmg_in: u16,
    pub pulses: u16,
    pub dps: i32,
    pub vision_radius: i32,
    pub scepter_pct_damage: i32,
    pub scepter_radius: i32,
    pub scepter_drag_per_tick: Fixed,
    pub pulled: Vec<(Entity, Vec2)>,
}

/// Match-scoped Enigma runtime state. Emits zero bytes to `StateHash` when empty.
#[derive(Clone, Debug, Default, PartialEq, Eq, Specimen, StateHash, IdleState)]
#[state_hash(ext = 0x61)]
pub struct EnigmaState {
    pub eidolons: Vec<EidolonTrack>,
    pub black_holes: Vec<BlackHoleChannel>,
}
