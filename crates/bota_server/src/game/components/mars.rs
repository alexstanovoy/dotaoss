//! World-level deterministic state for Mars's Spear of Mars projectiles and Arena of Blood walls.
//! Contributes zero bytes to `World`'s state hash when empty.

use bota_proto::{Fixed, Team, Vec2};

use crate::engine::{Fnv, StateHash, state_hash};
use crate::game::Entity;

/// Maximum concurrent Spear of Mars projectiles in flight (bounded DoS cap).
pub const MAX_MARS_SPEARS: usize = 16;

/// Maximum active Arena of Blood instances per owner (bounded DoS cap).
pub const MAX_ARENAS_PER_OWNER: usize = 2;

/// Maximum active Arena of Blood instances across a match (bounded DoS cap).
pub const MAX_ARENAS: usize = 16;

/// In-flight Spear of Mars linear projectile capable of skewering enemy heroes onto obstacles.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MarsSpear {
    pub owner: Entity,
    pub team: Team,
    pub pos: Vec2,
    pub dir: Vec2,
    pub distance_left: Fixed,
    pub speed_per_tick: Fixed,
    pub width: i32,
    pub vision_radius: i32,
    pub damage: i32,
    pub damage_amp_bp: i32,
    pub stun_ticks: u32,
    pub knockback_dist: i32,
    pub knockback_ticks: u32,
    pub max_impale: u8,
    pub skewered: Vec<Entity>,
    pub hit: Vec<Entity>,
    pub shard_trail: bool,
    pub shard_trail_ticks: u32,
    pub shard_trail_radius: i32,
    pub shard_dps: i32,
    pub shard_slow_pct: i16,
    pub shard_linger_ticks: u32,
    pub shard_interval: u16,
    pub trail_accum: Fixed,
    pub launch_tier: u8,
}

state_hash!(MarsSpear {
    owner,
    team,
    pos,
    dir,
    distance_left,
    speed_per_tick,
    width,
    vision_radius,
    damage,
    damage_amp_bp,
    stun_ticks,
    knockback_dist,
    knockback_ticks,
    max_impale,
    skewered,
    hit,
    shard_trail,
    shard_trail_ticks,
    shard_trail_radius,
    shard_dps,
    shard_slow_pct,
    shard_linger_ticks,
    shard_interval,
    trail_accum,
    launch_tier
});

/// Per-victim cooldown entry for Arena of Blood wall spear attacks.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ArenaSpearCooldown {
    pub victim: Entity,
    pub ready_tick: u32,
}

state_hash!(ArenaSpearCooldown { victim, ready_tick });

/// Active Arena of Blood circular barrier wall.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ArenaOfBlood {
    pub owner: Entity,
    pub team: Team,
    pub center: Vec2,
    pub radius: Fixed,
    pub formation_left: u16,
    pub remaining_ticks: u32,
    pub spear_damage: i32,
    pub spear_amp_bp: i32,
    pub spear_wall_dist: Fixed,
    pub spear_interval: u16,
    pub health_regen_tenths: i16,
    pub scepter: bool,
    pub kill_buff_ticks: u32,
    pub kill_buff_dmg_pct: i16,
    pub kill_buff_heal_pct: i16,
    pub trapped: Vec<Entity>,
    pub spear_cooldowns: Vec<ArenaSpearCooldown>,
}

state_hash!(ArenaOfBlood {
    owner,
    team,
    center,
    radius,
    formation_left,
    remaining_ticks,
    spear_damage,
    spear_amp_bp,
    spear_wall_dist,
    spear_interval,
    health_regen_tenths,
    scepter,
    kill_buff_ticks,
    kill_buff_dmg_pct,
    kill_buff_heal_pct,
    trapped,
    spear_cooldowns
});

/// Match-scoped Mars runtime state. Emits zero bytes to `StateHash` when empty.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct MarsState {
    pub spears: Vec<MarsSpear>,
    pub arenas: Vec<ArenaOfBlood>,
}

impl StateHash for MarsState {
    fn state_hash(&self, fnv: &mut Fnv) {
        if self.spears.is_empty() && self.arenas.is_empty() {
            return;
        }
        fnv.u8(0xc5);
        self.spears.state_hash(fnv);
        self.arenas.state_hash(fnv);
    }
}

#[cfg(test)]
impl crate::engine::Specimen for MarsState {
    fn low() -> Self {
        Self::default()
    }

    fn high() -> Self {
        Self {
            spears: vec![MarsSpear {
                owner: Entity::low(),
                team: Team::Radiant,
                pos: Vec2::ZERO,
                dir: Vec2 {
                    x: Fixed::ONE,
                    y: Fixed::ZERO,
                },
                distance_left: Fixed::from_int(900),
                speed_per_tick: Fixed::from_int(46),
                width: 125,
                vision_radius: 300,
                damage: 100,
                damage_amp_bp: 10_000,
                stun_ticks: 39,
                knockback_dist: 75,
                knockback_ticks: 8,
                max_impale: 1,
                skewered: vec![Entity::high()],
                hit: vec![Entity::high()],
                shard_trail: true,
                shard_trail_ticks: 300,
                shard_trail_radius: 200,
                shard_dps: 40,
                shard_slow_pct: 20,
                shard_linger_ticks: 60,
                shard_interval: 15,
                trail_accum: Fixed::ZERO,
                launch_tier: 0,
            }],
            arenas: vec![ArenaOfBlood {
                owner: Entity::low(),
                team: Team::Radiant,
                center: Vec2::ZERO,
                radius: Fixed::from_int(550),
                formation_left: 0,
                remaining_ticks: 165,
                spear_damage: 80,
                spear_amp_bp: 10_000,
                spear_wall_dist: Fixed::from_int(160),
                spear_interval: 30,
                health_regen_tenths: 1800,
                scepter: true,
                kill_buff_ticks: 600,
                kill_buff_dmg_pct: 45,
                kill_buff_heal_pct: 35,
                trapped: vec![Entity::high()],
                spear_cooldowns: vec![ArenaSpearCooldown {
                    victim: Entity::high(),
                    ready_tick: 30,
                }],
            }],
        }
    }
}
