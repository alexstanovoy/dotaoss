//! World-level deterministic state for Medusa's Mystic Snake projectiles, Gorgon's Grasp
//! expanding rings, and Stone Gaze facing trackers.
//! Contributes zero bytes to `World`'s state hash when empty.

use bota_proto::{Fixed, Team, Vec2};

use crate::engine::{Fnv, StateHash, state_hash};
use crate::game::Entity;

/// Maximum concurrent Mystic Snake projectiles in flight (bounded DoS cap).
pub const MAX_MYSTIC_SNAKES: usize = 16;

/// Maximum concurrent Gorgon's Grasp ring sequences (bounded DoS cap).
pub const MAX_GORGON_GRASPS: usize = 16;

/// Maximum concurrent active Stone Gaze instances (bounded DoS cap).
pub const MAX_STONE_GAZES: usize = 16;

/// In-flight Mystic Snake bouncing projectile.
#[derive(Clone, Debug, PartialEq, Eq)]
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

state_hash!(MysticSnakeFlight {
    owner,
    team,
    level,
    pos,
    target,
    returning,
    wait_ticks,
    speed_per_tick,
    return_speed_per_tick,
    bounce_radius,
    jump_delay,
    jumps_left,
    bounces_done,
    base_damage,
    scale_pct,
    mana_steal_pct,
    mana_stored,
    damage_amp_bp,
    stone_base_ticks,
    stone_inc_ticks,
    hit,
    reflected,
    primary_checked
});

/// Sequential expanding ground ring volley for Gorgon's Grasp.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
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
}

state_hash!(GorgonGraspVolley {
    owner,
    team,
    center,
    base_radius,
    radius_grow,
    volleys_left,
    volleys_done,
    next_volley_in,
    volley_interval,
    burst_damage,
    tick_damage,
    damage_interval,
    root_ticks,
    damage_amp_bp
});

/// Accumulated facing ticks for one enemy looking at an active Stone Gaze.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct StoneGazeWatcher {
    pub victim: Entity,
    pub face_ticks: u16,
}

state_hash!(StoneGazeWatcher { victim, face_ticks });

/// Active Stone Gaze facing-check aura instance.
#[derive(Clone, Debug, PartialEq, Eq)]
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

state_hash!(StoneGazeActive {
    owner,
    team,
    radius,
    remaining_ticks,
    slow_pct,
    face_ticks_needed,
    stone_ticks,
    watchers,
    petrified
});

/// Match-scoped Medusa runtime state. Emits zero bytes to `StateHash` when empty.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct MedusaState {
    pub snakes: Vec<MysticSnakeFlight>,
    pub grasps: Vec<GorgonGraspVolley>,
    pub stone_gazes: Vec<StoneGazeActive>,
}

impl StateHash for MedusaState {
    fn state_hash(&self, fnv: &mut Fnv) {
        if self.snakes.is_empty() && self.grasps.is_empty() && self.stone_gazes.is_empty() {
            return;
        }
        fnv.u8(0xf8);
        self.snakes.state_hash(fnv);
        self.grasps.state_hash(fnv);
        self.stone_gazes.state_hash(fnv);
    }
}

#[cfg(test)]
impl crate::engine::Specimen for MedusaState {
    fn low() -> Self {
        Self::default()
    }

    fn high() -> Self {
        Self {
            snakes: vec![MysticSnakeFlight {
                owner: Entity::low(),
                team: Team::Radiant,
                level: 0,
                pos: Vec2::ZERO,
                target: Entity::high(),
                returning: false,
                wait_ticks: 0,
                speed_per_tick: Fixed::from_int(26),
                return_speed_per_tick: Fixed::from_int(26),
                bounce_radius: 450,
                jump_delay: 8,
                jumps_left: 3,
                bounces_done: 0,
                base_damage: 90,
                scale_pct: 25,
                mana_steal_pct: 15,
                mana_stored: 0,
                damage_amp_bp: 10_000,
                stone_base_ticks: 0,
                stone_inc_ticks: 0,
                hit: vec![Entity::high()],
                reflected: false,
                primary_checked: false,
            }],
            grasps: vec![GorgonGraspVolley {
                owner: Entity::low(),
                team: Team::Radiant,
                center: Vec2::ZERO,
                base_radius: 150,
                radius_grow: 50,
                volleys_left: 3,
                volleys_done: 0,
                next_volley_in: 24,
                volley_interval: 8,
                burst_damage: 60,
                tick_damage: 2,
                damage_interval: 6,
                root_ticks: 24,
                damage_amp_bp: 10_000,
            }],
            stone_gazes: vec![StoneGazeActive {
                owner: Entity::low(),
                team: Team::Radiant,
                radius: 1200,
                remaining_ticks: 150,
                slow_pct: 35,
                face_ticks_needed: 60,
                stone_ticks: 60,
                watchers: vec![StoneGazeWatcher {
                    victim: Entity::high(),
                    face_ticks: 15,
                }],
                petrified: vec![Entity::high()],
            }],
        }
    }
}
