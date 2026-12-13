//! World-level deterministic state for Medusa's Mystic Snake projectiles, Gorgon's Grasp
//! expanding rings, and Stone Gaze facing trackers.
//! Contributes zero bytes to `World`'s state hash when empty.

use dotaoss_proto::{Fixed, Team, Vec2};

use crate::engine::{Specimen, StateHash};
use crate::game::Entity;

/// Maximum concurrent Mystic Snake projectiles in flight (bounded DoS cap).
pub const MAX_MYSTIC_SNAKES: usize = 16;

/// Maximum concurrent Gorgon's Grasp ring sequences (bounded DoS cap).
pub const MAX_GORGON_GRASPS: usize = 16;

/// Maximum concurrent active Stone Gaze instances (bounded DoS cap).
pub const MAX_STONE_GAZES: usize = 16;

/// In-flight Mystic Snake bouncing projectile.
#[derive(Clone, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct MysticSnakeFlight {
    pub owner: Entity,
    pub team: Team,
    pub level: u8,
    pub pos: Vec2,
    pub target: Entity,
    pub returning: bool,
    pub wait_ticks: u16,
    pub speed_per_tick: Fixed,
    pub return_speed_per_tick: Fixed,
    pub bounce_radius: i32,
    pub jump_delay: u16,
    pub jumps_left: u8,
    pub bounces_done: u8,
    pub base_damage: i32,
    pub scale_pct: i32,
    pub mana_steal_pct: i32,
    pub mana_stored: i32,
    pub damage_amp_bp: i32,
    pub stone_base_ticks: u32,
    pub stone_inc_ticks: u32,
    pub hit: Vec<Entity>,
    pub reflected: bool,
    pub primary_checked: bool,
}

/// Sequential expanding ground ring volley for Gorgon's Grasp.
#[derive(Clone, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct GorgonGraspVolley {
    pub owner: Entity,
    pub team: Team,
    pub center: Vec2,
    pub base_radius: i32,
    pub radius_grow: i32,
    pub volleys_left: u8,
    pub volleys_done: u8,
    pub next_volley_in: u16,
    pub volley_interval: u16,
    pub burst_damage: i32,
    pub tick_damage: i32,
    pub damage_interval: u16,
    pub root_ticks: u32,
    pub damage_amp_bp: i32,
    pub struck: crate::game::CastHitSet,
}

/// Accumulated facing ticks for one enemy looking at an active Stone Gaze.
#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct StoneGazeWatcher {
    pub victim: Entity,
    pub face_ticks: u16,
}

/// Active Stone Gaze facing-check aura instance.
#[derive(Clone, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct StoneGazeActive {
    pub owner: Entity,
    pub team: Team,
    pub radius: i32,
    pub remaining_ticks: u32,
    pub slow_pct: i16,
    pub face_ticks_needed: u16,
    pub stone_ticks: u32,
    pub watchers: Vec<StoneGazeWatcher>,
    pub petrified: Vec<Entity>,
}

/// Match-scoped Medusa runtime state. Emits zero bytes to `StateHash` when empty.
#[derive(Clone, Debug, Default, PartialEq, Eq, Specimen, StateHash)]
#[state_hash(ext = 0xf8)]
pub struct MedusaState {
    pub snakes: Vec<MysticSnakeFlight>,
    pub grasps: Vec<GorgonGraspVolley>,
    pub stone_gazes: Vec<StoneGazeActive>,
}

impl MedusaState {
    pub fn is_idle(&self) -> bool {
        let Self {
            snakes,
            grasps,
            stone_gazes,
        } = self;
        snakes.is_empty() && grasps.is_empty() && stone_gazes.is_empty()
    }
}
