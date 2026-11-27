//! World-level deterministic state for Jakiro's delayed Dual Breath fire waves,
//! active Ice Paths, Macropyre zones, and Double Trouble second-attack shots.
//! Contributes zero bytes to `World`'s state hash when empty.

use bota_proto::{DamageKind, Fixed, Team, Vec2};

use crate::engine::{Specimen, StateHash};
use crate::game::Entity;

/// Maximum concurrent pending Dual Breath fire waves (bounded DoS cap).
pub const MAX_DUAL_BREATH_FIRES: usize = 16;

/// Maximum concurrent active Ice Path walls (bounded DoS cap).
pub const MAX_ICE_PATHS: usize = 16;

/// Maximum units recorded as hit per Ice Path (bounded DoS cap).
pub const MAX_ICE_PATH_HITS: usize = 64;

/// Maximum concurrent active Macropyre zones (bounded DoS cap).
pub const MAX_MACROPYRES: usize = 16;

/// Maximum concurrent pending Double Trouble second attacks (bounded DoS cap).
pub const MAX_DOUBLE_TROUBLE_SHOTS: usize = 32;

/// Delayed Dual Breath fire wave queued to launch after `fire_delay`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct PendingDualBreathFire {
    pub owner: Entity,
    pub team: Team,
    pub origin: Vec2,
    pub dir: Vec2,
    pub total_distance: Fixed,
    pub speed_per_tick: Fixed,
    pub start_radius: i32,
    pub end_radius: i32,
    pub ticks_left: u16,
    pub burn_dps: i32,
    pub duration_ticks: u32,
}

/// An Ice Path linear wall (delays for `delay_ticks`, then persists for `remaining_ticks`).
#[derive(Clone, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct IcePathZone {
    pub owner: Entity,
    pub team: Team,
    pub start: Vec2,
    pub end: Vec2,
    pub radius: i32,
    pub delay_ticks: u16,
    pub remaining_ticks: u16,
    pub damage: i32,
    pub damage_amp_bp: i32,
    pub stun_ticks: u32,
    pub hit: Vec<Entity>,
}

/// Active Macropyre linear ground zone (with optional Scepter Pure/BKB-piercing & ice edges).
#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct MacropyreZone {
    pub owner: Entity,
    pub team: Team,
    pub start: Vec2,
    pub end: Vec2,
    pub half_width: i32,
    pub remaining_ticks: u16,
    pub burn_interval: u16,
    pub linger_ticks: u32,
    pub tick_damage: i32,
    pub damage_kind: DamageKind,
    pub pierces_bkb: bool,
    pub ice_edge_radius: i32,
    pub ice_edge_offset: i32,
    pub ice_edge_linger_ticks: u32,
    pub ice_edge_slow_pct: i16,
}

/// Delayed second attack projectile from Jakiro's Double Trouble innate.
#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct PendingDoubleTrouble {
    pub attacker: Entity,
    pub target: Entity,
    pub ticks_left: u16,
    pub damage_scale_bp: u16,
}

/// Match-scoped Jakiro runtime state. Emits zero bytes to `StateHash` when empty.
#[derive(Clone, Debug, Default, PartialEq, Eq, Specimen, StateHash)]
#[state_hash(ext = 0xf1)]
pub struct JakiroState {
    pub dual_breath_fires: Vec<PendingDualBreathFire>,
    pub ice_paths: Vec<IcePathZone>,
    pub macropyres: Vec<MacropyreZone>,
    pub double_troubles: Vec<PendingDoubleTrouble>,
}

impl JakiroState {
    pub fn is_idle(&self) -> bool {
        let Self {
            dual_breath_fires,
            ice_paths,
            macropyres,
            double_troubles,
        } = self;
        dual_breath_fires.is_empty()
            && ice_paths.is_empty()
            && macropyres.is_empty()
            && double_troubles.is_empty()
    }
}
