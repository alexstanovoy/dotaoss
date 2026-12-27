//! Magnus (`npc_dota_hero_magnataur`) abilities: Shockwave, Empower, Skewer,
//! Horn Toss (Scepter), Reverse Polarity, and Solid Core (innate).

use dotaoss_proto::{Fixed, Team, Vec2};

use crate::engine::{Entity, Specimen, StateHash};
use crate::game::{IdleState, World};

pub const MAX_SHOCKWAVES: usize = 32;
pub const MAX_SHOCKWAVE_PULLS: usize = 32;
pub const MAX_SKEWERS: usize = 16;
pub const MAX_HORN_TOSSES: usize = 32;
/// Distance in front of Magnus where Reverse Polarity places pulled enemies.
pub const RP_PULL_FRONT_OFFSET: i32 = 150;

#[derive(Clone, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct Shockwave {
    pub owner: Entity,
    pub team: Team,
    pub pos: Vec2,
    pub origin: Vec2,
    pub dir: Vec2,
    pub distance_left: Fixed,
    pub speed_per_tick: Fixed,
    pub width: i32,
    pub damage: i32,
    pub slow_pct: i16,
    pub slow_ticks: u32,
    pub pull_distance: i32,
    pub pull_ticks: u32,
    pub return_damage_pct: i32,
    pub return_offset: Vec2,
    pub returning: bool,
    pub hit: Vec<Entity>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct ShockwavePull {
    pub target: Entity,
    pub aim: Vec2,
    pub speed_per_tick: Fixed,
    pub ticks_left: u16,
}

#[derive(Clone, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct Skewer {
    pub owner: Entity,
    pub team: Team,
    /// Where the dash began: how far from it a victim ends up adds to its damage.
    pub from: Vec2,
    pub dir: Vec2,
    pub distance_left: Fixed,
    pub speed_per_tick: Fixed,
    pub radius: i32,
    pub tree_radius: i32,
    pub base_damage: i32,
    pub damage_distance_pct: i32,
    pub slow_pct: i16,
    pub slow_ticks: u32,
    pub tree_hit_damage: i32,
    pub cliff_hit_damage: i32,
    pub terrain_cd_ticks: u16,
    pub terrain_cd_left: u16,
    pub last_tier: u8,
    pub passengers: Vec<Entity>,
    /// The debuff immune it ran into: hurt as they were met and left where they stood.
    pub brushed: Vec<Entity>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct HornToss {
    pub target: Entity,
    pub owner: Entity,
    pub team: Team,
    pub from: Vec2,
    pub to: Vec2,
    pub stun_ticks: u32,
    pub total_ticks: u16,
    pub elapsed: u16,
}

/// Runtime state for Magnus's projectiles, pulls, Skewers, and Horn Tosses.
/// Emits zero bytes to `StateHash` when empty so existing determinism pins stay unchanged.
#[derive(Clone, Debug, Default, PartialEq, Eq, Specimen, StateHash, IdleState)]
#[state_hash(ext = 0x8a)]
pub struct MagnataurState {
    pub waves: Vec<Shockwave>,
    pub pulls: Vec<ShockwavePull>,
    pub skewers: Vec<Skewer>,
    pub horn_tosses: Vec<HornToss>,
}

impl World {
    /// Whether `unit` is actively dashing with Skewer.
    pub fn is_skewering(&self, unit: Entity) -> bool {
        self.magnataur.skewers.iter().any(|s| s.owner == unit)
    }
}
